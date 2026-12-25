# Проверка: перечисляем RT_GROUP_ICON (14) и RT_ICON (18) в exe
import ctypes
k32 = ctypes.windll.kernel32
LOAD_AS_DATA = 0x2
h = k32.LoadLibraryExW(r"X:\Strata\Workspace\wattledger\target\debug\wattledger-app.exe", 0, LOAD_AS_DATA)

def enum_names(h, rtype):
    out = []
    def cb(hmod, rtype, name, lparam):
        out.append(name)
        return True
    CB = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
    ok = k32.EnumResourceNamesW(h, ctypes.c_void_p(rtype), CB(cb), 0)
    return ok, out

print("RT_GROUP_ICON:", enum_names(h, 14))
print("RT_ICON:", enum_names(h, 18))
