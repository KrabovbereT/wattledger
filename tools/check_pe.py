# Парсинг PE: директория ресурсов exe
import struct

PATH = r"X:\Strata\Workspace\wattledger\target\debug\wattledger-app.exe"
data = open(PATH, "rb").read()
pe_off = struct.unpack_from("<I", data, 0x3C)[0]
assert data[pe_off:pe_off+4] == b"PE\0\0"
nsec = struct.unpack_from("<H", data, pe_off+4)[0]
opt_size = struct.unpack_from("<H", data, pe_off+18)[0]
opt = pe_off + 8
# Directory RVA: для PE32+ offset 112 (0x70)
dirs_off = opt + 112
rsrc_rva, rsrc_size = struct.unpack_from("<II", data, dirs_off + 2*2*8)  # index 2 = .rsrc
print("rsrc RVA:", rsrc_rva, "size:", rsrc_size)
if rsrc_rva == 0:
    print("НЕТ секции ресурсов")
else:
    # RVA -> file offset через секции
    secs = opt + opt_size
    def rva2off(rva):
        for i in range(nsec):
            o = secs + i*40
            va = struct.unpack_from("<I", data, o+12)[0]
            vs = struct.unpack_from("<I", data, o+8)[0]
            raw = struct.unpack_from("<I", data, o+16)[0]
            if va <= rva < va + vs:
                return raw + (rva - va)
        return None
    for i in range(nsec):
        o = secs + i*40
        name = data[o:o+8].rstrip(b"\0").decode("ascii", "replace")
        va, vs, raw, rs = struct.unpack_from("<IIII", data, o+8)
        print(f"sec {name} va={va} vs={vs} raw={raw}")
    base = rva2off(rsrc_rva)
    print("rsrc file offset:", base)
    if base is not None:
        n_named, n_id = struct.unpack_from("<HH", data, base + 12)
        print("root entries: named", n_named, "id", n_id)
        TYPES = {14: "RT_GROUP_ICON", 18: "RT_ICON", 16: "RT_VERSION", 24: "RT_MANIFEST", 3: "RT_ICON_NAME"}
        for i in range(n_named + n_id):
            e = base + 16 + i*8
            idv, off = struct.unpack_from("<II", data, e)
            t = TYPES.get(idv, str(idv))
            # поддерево: посчитать кол-во под-записей
            sub = base + (off & 0x7FFFFFFF)
            nn, ni = struct.unpack_from("<HH", data, sub + 12)
            print("type:", t, "entries:", nn + ni)
