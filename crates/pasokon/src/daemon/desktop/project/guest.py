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


def possible_owner():
    return "%d:%d" % (os.getuid(), os.getgid())


def begin(request):
    source = request.get("source")
    stage = stage_dir(request.get("stage"))
    if not isinstance(source, str):
        fail("backend")
    root_st = lstat(ROOT)
    if root_st is not None:
        if not stat.S_ISDIR(root_st.st_mode):
            fail("no_folder")
    else:
        try:
            os.mkdir(ROOT, 0o755)
        except PermissionError:
            try:
                subprocess.run(["sudo", "-n", "mkdir", "--", ROOT], check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                subprocess.run(["sudo", "-n", "chown", "--", possible_owner(), ROOT],
                               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            except Exception as error:
                if error_code(error) == "disk_full":
                    fail("disk_full")
                fail("no_folder")
        except OSError as error:
            fail("disk_full" if error_code(error) == "disk_full" else "no_folder")
        root_st = lstat(ROOT)
        if root_st is None or not stat.S_ISDIR(root_st.st_mode):
            fail("no_folder")
    pasokon_st = lstat(PASOKON)
    if pasokon_st is not None and not stat.S_ISDIR(pasokon_st.st_mode):
        fail("not_ours")
    synced = load_synced() if pasokon_st is not None else None
    try:
        names = [name for name in os.listdir(ROOT) if name != ".pasokon"]
    except OSError as error:
        fail(error_code(error))
    if names and synced is None:
        fail("not_ours")
    if pasokon_st is None:
        try:
            os.mkdir(PASOKON, 0o700)
            os.chmod(PASOKON, 0o700)
        except OSError as error:
            fail(error_code(error))
    now = time.time()
    try:
        old_stages = os.listdir(PASOKON)
    except OSError as error:
        fail(error_code(error))
    for name in old_stages:
        if not name.startswith("stage-"):
            continue
        path = os.path.join(PASOKON, name)
        st = lstat(path)
        if st is None or not stat.S_ISDIR(st.st_mode):
            continue
        if now - st.st_mtime > 3600:
            try:
                remove_tree(path)
            except OSError:
                pass
    if lstat(stage) is not None:
        try:
            remove_tree(stage)
        except OSError as error:
            fail(error_code(error))
    try:
        os.mkdir(stage, 0o700)
        os.chmod(stage, 0o700)
        parts = os.path.join(stage, "parts")
        os.mkdir(parts, 0o700)
        os.chmod(parts, 0o700)
    except OSError as error:
        fail(error_code(error))
    ok({})


def inside_path(parts):
    current = ROOT
    root_st = lstat(ROOT)
    if root_st is None or not stat.S_ISDIR(root_st.st_mode):
        return None
    for part in parts[:-1]:
        current = os.path.join(current, part)
        st = lstat(current)
        if st is None or not stat.S_ISDIR(st.st_mode):
            return None
    final = os.path.join(current, parts[-1])
    st = lstat(final)
    if st is None or not stat.S_ISREG(st.st_mode):
        return None
    return final, st


def compare(request):
    stage = stage_dir(request.get("stage"))
    data = load_list(stage)
    files = data["files"]
    synced = load_synced()
    if synced is None or synced["source"] != data["source"]:
        ok({"need": list(range(len(files)))})
    need = []
    for index, item in enumerate(files):
        parts = path_parts(item["path"])
        found = inside_path(parts)
        if found is None:
            need.append(index)
            continue
        path, st = found
        if st.st_size != item["size"]:
            need.append(index)
            continue
        if bool(st.st_mode & stat.S_IXUSR) != item["exec"]:
            need.append(index)
            continue
        try:
            digest = sha_text(path)
        except OSError:
            digest = None
        if digest != item["sha256"]:
            need.append(index)
    ok({"need": need})


class Inflate:
    def __init__(self, parts, limit):
        self.parts = parts
        self.limit = limit
        self.index = -1
        self.fd = None
        self.decomp = zlib.decompressobj()
        self.inflated = 0
        self.pending = b""

    def close(self):
        if self.fd is not None:
            os.close(self.fd)
            self.fd = None

    def next_compressed(self):
        while True:
            if self.fd is None:
                self.index += 1
                if self.index >= len(self.parts):
                    return None
                try:
                    fd = os.open(self.parts[self.index], os.O_RDONLY | NOFOLLOW)
                    st = os.fstat(fd)
                except OSError:
                    raise Damaged()
                if not stat.S_ISREG(st.st_mode):
                    os.close(fd)
                    raise Damaged()
                self.fd = fd
            try:
                data = os.read(self.fd, BLOCK)
            except OSError:
                raise Damaged()
            if data:
                return data
            os.close(self.fd)
            self.fd = None

    def pump(self):
        while True:
            if self.decomp.eof:
                return None
            if self.decomp.unconsumed_tail:
                data = self.decomp.unconsumed_tail
            else:
                data = self.next_compressed()
                if data is None:
                    raise Damaged()
            try:
                out = self.decomp.decompress(data, BLOCK)
            except zlib.error:
                raise Damaged()
            if out:
                self.inflated += len(out)
                if self.inflated > self.limit:
                    raise Damaged()
                return out

    def read(self, want):
        if not self.pending:
            chunk = self.pump()
            if chunk is None:
                raise Damaged()
            self.pending = chunk
        take = min(want, len(self.pending))
        out = self.pending[:take]
        self.pending = self.pending[take:]
        return out

    def finish(self):
        if self.pending:
            raise Damaged()
        if self.decomp.eof:
            if self.decomp.unused_data or self.decomp.unconsumed_tail:
                raise Damaged()
        else:
            extra = self.pump()
            if extra is not None:
                raise Damaged()
        if self.fd is not None:
            try:
                more = os.read(self.fd, 1)
            except OSError:
                raise Damaged()
            if more:
                raise Damaged()
            os.close(self.fd)
            self.fd = None
        if self.index + 1 < len(self.parts):
            raise Damaged()


def unpack(request):
    stage = stage_dir(request.get("stage"))
    need = request.get("need")
    data = load_list(stage)
    files = data["files"]
    if not isinstance(need, list):
        raise Damaged()
    last = -1
    limit = 0
    for index in need:
        if type(index) is not int or index <= last or index >= len(files):
            raise Damaged()
        last = index
        limit += files[index]["size"]
    files_dir = os.path.join(stage, "files")
    try:
        os.mkdir(files_dir, 0o700)
    except OSError as error:
        fail(error_code(error))
    parts_dir = os.path.join(stage, "parts")
    try:
        names = sorted(os.listdir(parts_dir))
    except OSError:
        raise Damaged()
    numbers = []
    for name in names:
        if not name.isdigit() or len(name) != 4:
            raise Damaged()
        numbers.append(int(name))
    if numbers != list(range(len(numbers))):
        raise Damaged()
    part_paths = [os.path.join(parts_dir, name) for name in names]
    inflate = Inflate(part_paths, limit)
    try:
        for index in need:
            item = files[index]
            path = os.path.join(files_dir, str(index))
            try:
                fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | NOFOLLOW, 0o600)
            except OSError:
                raise Damaged()
            digest = hashlib.sha256()
            remaining = item["size"]
            try:
                while remaining > 0:
                    chunk = inflate.read(min(BLOCK, remaining))
                    write_all(fd, chunk)
                    digest.update(chunk)
                    remaining -= len(chunk)
            finally:
                os.close(fd)
            if digest.hexdigest() != item["sha256"]:
                raise Damaged()
        inflate.finish()
    except OSError as error:
        fail(error_code(error))
    finally:
        inflate.close()
    ok({})


def ensure_folders(parts):
    current = ROOT
    for part in parts[:-1]:
        current = os.path.join(current, part)
        st = lstat(current)
        if st is None:
            os.mkdir(current, 0o755)
            os.chmod(current, 0o755)
        elif not stat.S_ISDIR(st.st_mode):
            os.unlink(current)
            os.mkdir(current, 0o755)
            os.chmod(current, 0o755)


def remove_empty_parents(path):
    current = path
    while current.startswith(ROOT + os.sep):
        st = lstat(current)
        if st is None or not stat.S_ISDIR(st.st_mode):
            break
        try:
            os.rmdir(current)
        except OSError:
            break
        current = os.path.dirname(current)


def place_file(stage, index, item):
    parts = path_parts(item["path"])
    ensure_folders(parts)
    target = os.path.join(ROOT, *parts)
    st = lstat(target)
    if st is not None and stat.S_ISDIR(st.st_mode):
        remove_tree(target)
    source = os.path.join(stage, "files", str(index))
    try:
        src_st = os.lstat(source)
    except OSError:
        raise Damaged()
    if not stat.S_ISREG(src_st.st_mode):
        raise Damaged()
    os.chmod(source, 0o755 if item["exec"] else 0o644)
    os.utime(source, None)
    os.replace(source, target)


def place_link(parts, target):
    ensure_folders(parts)
    path = os.path.join(ROOT, *parts)
    st = lstat(path)
    if st is not None and stat.S_ISDIR(st.st_mode):
        remove_tree(path)
    parent = os.path.dirname(path)
    temp = os.path.join(parent, ".pasokon-link-" + os.urandom(8).hex())
    for _ in range(16):
        try:
            os.symlink(target, temp)
            break
        except FileExistsError:
            temp = os.path.join(parent, ".pasokon-link-" + os.urandom(8).hex())
    else:
        raise Damaged()
    try:
        os.replace(temp, path)
    except OSError:
        try:
            os.unlink(temp)
        except OSError:
            pass
        raise


def commit(request):
    stage = stage_dir(request.get("stage"))
    source = request.get("source")
    need = request.get("need")
    if not isinstance(source, str) or not isinstance(need, list):
        fail("backend")
    data = load_list(stage)
    files = data["files"]
    links = data["links"]
    last = -1
    for index in need:
        if type(index) is not int or index <= last or index >= len(files):
            raise Damaged()
        last = index
    try:
        fd = os.open(LOCK, os.O_RDWR | os.O_CREAT | NOFOLLOW, 0o600)
    except OSError:
        fail("backend")
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError as error:
        os.close(fd)
        if error.errno in (errno.EAGAIN, errno.EACCES, errno.EWOULDBLOCK):
            fail("busy")
        fail("backend")
    old = load_synced()
    old_paths = list(dict.fromkeys(old["files"])) if old is not None else []
    old_source = old["source"] if old is not None else None
    new_paths = [item["path"] for item in files] + [item["path"] for item in links]
    new_set = set(new_paths)
    write_json(SYNCED, {
        "version": 1,
        "source": source,
        "state": "applying",
        "files": sorted(set(old_paths) | new_set),
    })
    extras = [path for path in old_paths if path not in new_set]
    removed = 0
    for path in extras:
        parts = path_parts(path)
        st = lstat(os.path.join(ROOT, *parts))
        if st is not None and not stat.S_ISDIR(st.st_mode):
            removed += 1
    try:
        if old_source != source:
            for name in os.listdir(ROOT):
                if name != ".pasokon":
                    remove_tree(os.path.join(ROOT, name))
        for index in need:
            place_file(stage, index, files[index])
        for link in links:
            place_link(path_parts(link["path"]), link["target"])
        if old_source == source:
            for path in extras:
                parts = path_parts(path)
                target = os.path.join(ROOT, *parts)
                st = lstat(target)
                if st is None or stat.S_ISDIR(st.st_mode):
                    continue
                os.unlink(target)
                remove_empty_parents(os.path.dirname(target))
        write_json(SYNCED, {
            "version": 1,
            "source": source,
            "state": "done",
            "files": sorted(new_set),
        })
        remove_tree(stage)
    except OSError as error:
        os.close(fd)
        fail(error_code(error))
    except Damaged:
        os.close(fd)
        fail("damaged")
    try:
        fcntl.flock(fd, fcntl.LOCK_UN)
    except OSError:
        pass
    os.close(fd)
    ok({"changed": len(need), "removed": removed})


def cleanup(request):
    stage = stage_dir(request.get("stage"))
    st = lstat(stage)
    if st is not None:
        try:
            if stat.S_ISDIR(st.st_mode):
                remove_tree(stage)
            else:
                os.unlink(stage)
        except OSError as error:
            fail(error_code(error))
    ok({})


def main():
    try:
        request = json.loads(sys.stdin.read())
        if not isinstance(request, dict):
            fail("backend")
        op = request.get("op")
        if op == "begin":
            begin(request)
        if op == "compare":
            compare(request)
        if op == "unpack":
            unpack(request)
        if op == "commit":
            commit(request)
        if op == "cleanup":
            cleanup(request)
        fail("backend")
    except Damaged:
        fail("damaged")
    except OSError as error:
        fail(error_code(error))
    except SystemExit:
        raise
    except Exception:
        fail("backend")


main()
