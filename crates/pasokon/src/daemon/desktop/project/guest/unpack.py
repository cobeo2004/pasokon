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
            except FileExistsError:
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

