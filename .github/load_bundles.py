"""Loads the built plugins as a host would and reads what they offer."""

import ctypes
import pathlib
import platform
import sys

U32, PTR, TEXT = ctypes.c_uint32, ctypes.c_void_p, ctypes.c_char_p


class Entry(ctypes.Structure):
    _fields_ = [
        ("version", U32 * 3),
        ("init", ctypes.CFUNCTYPE(ctypes.c_bool, TEXT)),
        ("deinit", ctypes.CFUNCTYPE(None)),
        ("get_factory", ctypes.CFUNCTYPE(PTR, TEXT)),
    ]


class Descriptor(ctypes.Structure):
    _fields_ = [("version", U32 * 3), ("id", TEXT), ("name", TEXT)]


class Factory(ctypes.Structure):
    _fields_ = [
        ("count", ctypes.CFUNCTYPE(U32, PTR)),
        ("descriptor", ctypes.CFUNCTYPE(ctypes.POINTER(Descriptor), PTR, U32)),
    ]


root = pathlib.Path(sys.argv[1]).resolve()
clap, vst3 = {
    "Darwin": ("eight-rs.clap/Contents/MacOS/eight-rs", "eight-rs.vst3/Contents/MacOS/eight-rs"),
    "Windows": ("eight-rs.clap", "eight-rs.vst3/Contents/x86_64-win/eight-rs.vst3"),
    "Linux": ("eight-rs.clap", "eight-rs.vst3/Contents/x86_64-linux/eight-rs.so"),
}[platform.system()]

entry = Entry.in_dll(ctypes.CDLL(str(root / clap)), "clap_entry")
assert entry.init(str(root / "eight-rs.clap").encode())
at = entry.get_factory(b"clap.plugin-factory")
factory = ctypes.cast(at, ctypes.POINTER(Factory)).contents
assert factory.count(at) == 1
plugin = factory.descriptor(at, 0).contents
assert plugin.name == b"eight-rs", plugin.name
print("CLAP", plugin.id.decode(), plugin.name.decode())
entry.deinit()

library = ctypes.CDLL(str(root / vst3))
library.GetPluginFactory.restype = PTR
assert library.GetPluginFactory()
print("VST3 has a factory")
