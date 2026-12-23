import os, ctypes
from ctypes import wintypes as wt
def guard(tid=None):
 u=ctypes.WinDLL('user32',use_last_error=True)
 u.GetThreadDesktop.argtypes=(wt.DWORD,)
 u.GetThreadDesktop.restype=wt.HANDLE
 u.GetUserObjectInformationW.argtypes=(wt.HANDLE,ctypes.c_int,ctypes.c_void_p,wt.DWORD,ctypes.POINTER(wt.DWORD))
 n=wt.DWORD(); buf=ctypes.create_unicode_buffer(320)
 assert u.GetUserObjectInformationW(u.GetThreadDesktop(tid or ctypes.windll.kernel32.GetCurrentThreadId()),2,buf,ctypes.sizeof(buf),ctypes.byref(n))
 assert buf.value.startswith('AgentOS-Test-') and buf.value==os.environ['AGENTOS_TEST_DESKTOP'], "isolated desktop required"
guard()
