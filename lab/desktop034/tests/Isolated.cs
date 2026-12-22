// Windows test runner. No switch to the new desktop. Its children cannot steal
// focus or paint on the current desktop. The fixture separately checks its own desktop.
using System;
using System.Text;
using System.IO;
using System.Runtime.InteropServices;
internal static class TestDesktop {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct Startup {
        public int cb; public string unused,desktop,title;
        public int x,y,w,h,cx,cy,attr,flags; public short show,size;
        public IntPtr reserved,input,output,error;
    }
    [StructLayout(LayoutKind.Sequential)] struct Proc { public IntPtr process,thread; public int pid,tid; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode,SetLastError=true)]
    static extern IntPtr CreateDesktop(string name,IntPtr dev,IntPtr dm,uint flags,uint access,IntPtr sa);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr h);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CreateProcess(string name,StringBuilder line,IntPtr ps,IntPtr ts,bool inherit,uint flags,IntPtr env,string cwd,ref Startup startup,out Proc proc);
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int code);
    [DllImport("kernel32.dll")] static extern bool SetHandleInformation(IntPtr h,uint mask,uint flags);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr p,uint ms);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr p,out int result);
    static int Main(string[] args) {
        if(args.Length<2 || !Path.IsPathRooted(args[0]) || !Path.GetFileName(args[0]).Equals("node.exe",StringComparison.OrdinalIgnoreCase) || !File.Exists(args[1]))return 3;
        string name="AgentOS-Test-"+Guid.NewGuid().ToString("N");
        IntPtr desktop=CreateDesktop(name,IntPtr.Zero,IntPtr.Zero,0,0xCF,IntPtr.Zero);
        if(desktop==IntPtr.Zero)throw new System.ComponentModel.Win32Exception();
        try{
            var si=new Startup{cb=Marshal.SizeOf(typeof(Startup)),desktop=name,flags=0x100,
                input=GetStdHandle(-10),output=GetStdHandle(-11),error=GetStdHandle(-12)};
            foreach(var handle in new[]{si.input,si.output,si.error})SetHandleInformation(handle,1,1);
            var command=new StringBuilder();
            foreach(var arg in args){if(arg.Contains("\"") || arg.EndsWith("\\"))return 4;command.Append("\""+arg+"\" ");}
            Environment.SetEnvironmentVariable("AGENTOS_TEST_DESKTOP",name);
            Proc proc;
            if(!CreateProcess(args[0],command,IntPtr.Zero,IntPtr.Zero,true,0x08000000,IntPtr.Zero,Environment.CurrentDirectory,ref si,out proc))
                throw new System.ComponentModel.Win32Exception();
            CloseHandle(proc.thread);
            try{
                Console.WriteLine("Test desktop created without switching the interactive desktop.");
                if(WaitForSingleObject(proc.process,180000)!=0)return 5;
                int result;
                return GetExitCodeProcess(proc.process,out result)?result:6;
            }finally{CloseHandle(proc.process);}
        }finally{CloseDesktop(desktop);}
    }
}
