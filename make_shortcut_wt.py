"""Create a .lnk shortcut (no COM) that launches netwatch via Windows Terminal profile."""
import struct
import os

TARGET = r'C:\Users\Administrator\AppData\Local\Microsoft\WindowsApps\wt.exe'
ARGS = r'-p "{9f3c7a41-5d28-4e19-8b62-3c0e7a9d4f11}"'
ICON = r'E:\netwatch\dist\netwatch.ico'
WORKDIR = r'E:\netwatch\dist'
DESKTOP = r'C:\Users\Administrator\Desktop'
NAME = 'Netwatch 网络监控'
OUT = os.path.join(DESKTOP, NAME + '.lnk')


def u16(v):
    return struct.pack('<H', v)


def u32(v):
    return struct.pack('<I', v)


def u64(v):
    return struct.pack('<Q', v)


def ustr(s):
    b = s.encode('utf-16le')
    return u16(len(s)) + b


CLSID = bytes.fromhex('0002140100000000C000000000000046')

local_base_path = TARGET.encode('ascii') + b'\x00'
volume_label = b'\x00'
volume_id_size = 4 + 4 + 4 + 4 + len(volume_label)
volume_id = u32(volume_id_size) + u32(3) + u32(0) + u32(16) + volume_label
header_size = 0x1C
volume_id_offset = header_size
local_base_path_offset = volume_id_offset + volume_id_size
suffix_offset = local_base_path_offset + len(local_base_path)
common_path_suffix = b'\x00'
link_info_size = suffix_offset + len(common_path_suffix)
link_info = (
    u32(link_info_size) + u32(header_size) + u32(1) +
    u32(volume_id_offset) + u32(local_base_path_offset) +
    u32(0) + u32(suffix_offset) +
    volume_id + local_base_path + common_path_suffix
)

HAS_LINK_INFO = 0x2
HAS_NAME = 0x4
HAS_WORKING_DIR = 0x10
HAS_ARGUMENTS = 0x20
HAS_ICON_LOCATION = 0x40
IS_UNICODE = 0x80
flags = HAS_LINK_INFO | HAS_NAME | HAS_WORKING_DIR | HAS_ARGUMENTS | HAS_ICON_LOCATION | IS_UNICODE

header = (
    u32(0x4C) + CLSID + u32(flags) + u32(0x20) +
    u64(0) + u64(0) + u64(0) +
    u32(0) + u32(0) + u32(1) + u16(0) +
    u16(0) + u32(0) + u32(0)
)
assert len(header) == 76, len(header)

# StringData order: NAME, RELATIVE_PATH, WORKING_DIR, ARGUMENTS, ICON_LOCATION
string_data = ustr(NAME) + ustr(WORKDIR) + ustr(ARGS) + ustr(ICON)
terminal = u32(0)

data = header + link_info + string_data + terminal
with open(OUT, 'wb') as f:
    f.write(data)
print('LNK updated:', OUT, len(data), 'bytes')
print('  target  =', TARGET)
print('  args    =', ARGS)
print('  icon    =', ICON)
