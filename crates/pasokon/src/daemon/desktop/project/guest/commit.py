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


def give_up(stage, code):
    try:
        remove_tree(stage)
    except OSError:
        pass
    fail(code)


def commit(request):
    stage = stage_dir(request.get("stage"))
    source = request.get("source")
    need = request.get("need")
    if not isinstance(source, str) or not isinstance(need, list):
        fail("backend")
    replace = request.get("replace", True)
    if type(replace) is not bool:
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
            give_up(stage, "busy")
        give_up(stage, "backend")
    old = load_synced()
    if other_project(old, source, replace):
        give_up(stage, "other_project")
    if old is None and any(name != ".pasokon" for name in os.listdir(ROOT)):
        give_up(stage, "not_ours")
    if (old is None or old["source"] != source) and len(need) != len(files):
        # Another sync took this folder after the comparison.
        give_up(stage, "busy")
    old_paths = list(dict.fromkeys(old["files"])) if old is not None else []
    old_source = old["source"] if old is not None else None
    new_paths = [item["path"] for item in files] + [item["path"] for item in links]
    new_set = set(new_paths)
    old_source_value = old_source if old_source is not None else ""
    joined_paths = sorted(set(old_paths) | new_set)
    extras = [path for path in old_paths if path not in new_set]
    removed = 0
    for path in extras:
        found = inside_path(path_parts(path))
        if found is not None and not stat.S_ISDIR(found[1].st_mode):
            removed += 1
    try:
        if old_source != source:
            write_json(SYNCED, {
                "version": 1,
                "source": old_source_value,
                "state": "applying",
                "files": joined_paths,
            })
            for name in os.listdir(ROOT):
                if name != ".pasokon":
                    remove_tree(os.path.join(ROOT, name))
            write_json(SYNCED, {
                "version": 1,
                "source": source,
                "state": "applying",
                "files": sorted(new_set),
            })
        else:
            write_json(SYNCED, {
                "version": 1,
                "source": source,
                "state": "applying",
                "files": joined_paths,
            })
        for index in need:
            place_file(stage, index, files[index])
        for link in links:
            place_link(path_parts(link["path"]), link["target"])
        if old_source == source:
            for path in extras:
                found = inside_path(path_parts(path))
                if found is None or stat.S_ISDIR(found[1].st_mode):
                    continue
                target = found[0]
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
        give_up(stage, error_code(error))
    except Damaged:
        os.close(fd)
        give_up(stage, "damaged")
    try:
        fcntl.flock(fd, fcntl.LOCK_UN)
    except OSError:
        pass
    os.close(fd)
    ok({"changed": len(need), "removed": removed})
