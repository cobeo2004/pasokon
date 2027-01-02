import errno
import fcntl
import hashlib
import json
import os
import stat
import subprocess
import sys
import time
import zlib

ROOT = os.path.normpath(sys.argv[1] if len(sys.argv) > 1 else "/workspace")
PASOKON = os.path.join(ROOT, ".pasokon")
SYNCED = os.path.join(PASOKON, "synced.json")
LOCK = os.path.join(PASOKON, "lock")
HEX = "0123456789abcdef"
NOFOLLOW = getattr(os, "O_NOFOLLOW", 0)
BLOCK = 64 * 1024


class Damaged(Exception):
    pass


def fail(code):
    sys.stdout.write(json.dumps({"ok": False, "error": code}, separators=(",", ":")))
    sys.exit(0)


def ok(result):
    sys.stdout.write(json.dumps({"ok": True, "result": result}, separators=(",", ":")))
    sys.exit(0)


def error_code(error):
    if isinstance(error, OSError) and error.errno in (errno.ENOSPC, errno.EDQUOT):
        return "disk_full"
    return "backend"


def lstat(path):
    try:
        return os.lstat(path)
    except OSError as error:
        if error.errno in (errno.ENOENT, errno.ENOTDIR):
            return None
        raise


def inside_path(parts):
    """The path and lstat below ROOT, or None when a parent is not a real folder."""
    current = ROOT
    for part in [None] + parts[:-1]:
        if part is not None:
            current = os.path.join(current, part)
        st = lstat(current)
        if st is None or not stat.S_ISDIR(st.st_mode):
            return None
    final = os.path.join(current, parts[-1])
    st = lstat(final)
    return None if st is None else (final, st)


def stage_dir(stage):
    if not isinstance(stage, str) or len(stage) != 16:
        fail("backend")
    if any(char not in HEX for char in stage):
        fail("backend")
    return os.path.join(PASOKON, "stage-" + stage)


def path_parts(path):
    if not isinstance(path, str) or not path or "\0" in path or path.startswith("/"):
        return None
    parts = path.split("/")
    if any(part in ("", ".", "..") for part in parts):
        return None
    return parts


def sha_text(path):
    digest = hashlib.sha256()
    fd = os.open(path, os.O_RDONLY | NOFOLLOW)
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            return None
        while True:
            chunk = os.read(fd, BLOCK)
            if not chunk:
                break
            digest.update(chunk)
    finally:
        os.close(fd)
    return digest.hexdigest()


def read_json(path):
    try:
        fd = os.open(path, os.O_RDONLY | NOFOLLOW)
    except OSError:
        return None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_size > 64 * 1024 * 1024:
            return None
        data = bytearray()
        while True:
            chunk = os.read(fd, BLOCK)
            if not chunk:
                break
            data.extend(chunk)
        return json.loads(data.decode("utf-8"))
    except (OSError, UnicodeDecodeError, ValueError):
        return None
    finally:
        os.close(fd)


def valid_sha(value):
    return isinstance(value, str) and len(value) == 64 and all(c in HEX for c in value)


def other_project(synced, source, replace):
    if replace or synced is None:
        return False
    return synced["source"] not in ("", source)


def load_synced():
    data = read_json(SYNCED)
    if not isinstance(data, dict):
        return None
    if type(data.get("version")) is not int or data["version"] != 1:
        return None
    if not isinstance(data.get("source"), str):
        return None
    if data.get("state") not in ("done", "applying"):
        return None
    paths = data.get("files")
    if not isinstance(paths, list):
        return None
    if any(path_parts(path) is None for path in paths):
        return None
    return data


def valid_link(link):
    if not isinstance(link, dict):
        return False
    path = path_parts(link.get("path"))
    target = link.get("target")
    if path is None or not isinstance(target, str) or not target or "\0" in target:
        return False
    if target.startswith("/"):
        return False
    stack = path[:-1]
    for part in target.split("/"):
        if part in ("", "."):
            continue
        if part == "..":
            if not stack:
                return False
            stack.pop()
        else:
            stack.append(part)
    return True


def load_list(stage):
    data = read_json(os.path.join(stage, "list.json"))
    if not isinstance(data, dict):
        raise Damaged()
    if not isinstance(data.get("source"), str):
        raise Damaged()
    files = data.get("files")
    links = data.get("links")
    if not isinstance(files, list) or not isinstance(links, list):
        raise Damaged()
    for item in files:
        if not isinstance(item, dict):
            raise Damaged()
        if path_parts(item.get("path")) is None:
            raise Damaged()
        if type(item.get("size")) is not int or item["size"] < 0:
            raise Damaged()
        if not valid_sha(item.get("sha256")) or type(item.get("exec")) is not bool:
            raise Damaged()
    if any(not valid_link(item) for item in links):
        raise Damaged()
    paths = [item["path"] for item in files] + [item["path"] for item in links]
    if len(set(paths)) != len(paths):
        raise Damaged()
    return data


def write_all(fd, data):
    view = memoryview(data)
    while view:
        count = os.write(fd, view)
        view = view[count:]


def remove_tree(path):
    st = lstat(path)
    if st is None:
        return
    if stat.S_ISDIR(st.st_mode):
        for name in os.listdir(path):
            remove_tree(os.path.join(path, name))
        os.rmdir(path)
    else:
        os.unlink(path)


def write_json(path, value):
    data = json.dumps(value, separators=(",", ":")).encode("utf-8")
    temp = os.path.join(os.path.dirname(path), ".tmp-" + os.urandom(8).hex())
    fd = os.open(temp, os.O_WRONLY | os.O_CREAT | os.O_EXCL | NOFOLLOW, 0o600)
    try:
        write_all(fd, data)
        os.fsync(fd)
    finally:
        os.close(fd)
    try:
        os.replace(temp, path)
    except OSError:
        try:
            os.unlink(temp)
        except OSError:
            pass
        raise

