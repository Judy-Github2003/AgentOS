using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Forms;

// A COM-visible object scoped to this test process. No registration.
[ComVisible(true), ClassInterface(ClassInterfaceType.AutoDispatch)]
public sealed class LocalPreview {
    private readonly string op;
    public LocalPreview(string id) { op = id; }
    public string Preview() { return "read-only-" + op; }
}

sealed class DesktopProbe {
    sealed class TestForm : Form {
        protected override bool ShowWithoutActivation { get { return true; } }
        public TestForm(string op) {
            ShowInTaskbar = false;
            Text = "Synthetic-" + op;
            StartPosition = FormStartPosition.Manual;
            Location = new Point(-31000, -31000);
            FormBorderStyle = FormBorderStyle.None;
            Button btn = new Button { Text = "Preview-" + op, AccessibleName = "Preview-" + op, Dock = DockStyle.Fill };
            btn.Click += (s,e) => { btn.AccessibleName = "Previewed-" + op; btn.Text = btn.AccessibleName; };
            Controls.Add(btn);
            var timer = new System.Windows.Forms.Timer { Interval = 20000 };
            timer.Tick += (s,e) => { timer.Stop(); Close(); };
            timer.Start();
        }
    }

    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int Resolve(IntPtr self, ref Guid iid, ref IntPtr names, uint count, uint locale, out int dispid);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int Call(IntPtr self, int dispid, ref Guid iid, uint locale, ushort flags,
                      ref System.Runtime.InteropServices.ComTypes.DISPPARAMS args, IntPtr result, IntPtr ex, IntPtr arg);
    [DllImport("oleaut32.dll")] static extern int VariantClear(IntPtr result);

    static void CheckCom(string op) {
        var obj = new LocalPreview(op);
        IntPtr disp = Marshal.GetIDispatchForObject(obj);
        IntPtr name = Marshal.StringToCoTaskMemUni("Preview");
        IntPtr wrong = Marshal.StringToCoTaskMemUni("NoSuchAction");
        IntPtr result = Marshal.AllocCoTaskMem(24);
        Marshal.WriteInt16(result,0);
        try {
            var table = Marshal.ReadIntPtr(disp);
            var resolve = (Resolve)Marshal.GetDelegateForFunctionPointer(Marshal.ReadIntPtr(table, 5 * IntPtr.Size), typeof(Resolve));
            var call = (Call)Marshal.GetDelegateForFunctionPointer(Marshal.ReadIntPtr(table, 6 * IntPtr.Size), typeof(Call));
            Guid iid = Guid.Empty;
            int method, bad;
            int hr = resolve(disp, ref iid, ref wrong, 1, 0, out bad);
            if ((uint)hr != 0x80020006u) throw new Exception("Expected DISP_E_UNKNOWNNAME");
            Marshal.ThrowExceptionForHR(resolve(disp, ref iid, ref name, 1, 0, out method));
            var args = new System.Runtime.InteropServices.ComTypes.DISPPARAMS();
            Marshal.ThrowExceptionForHR(call(disp, method, ref iid, 0, 1, ref args, result, IntPtr.Zero, IntPtr.Zero));
            string receipt = (string)Marshal.GetObjectForNativeVariant(result);
            if (receipt != "read-only-" + op) throw new Exception("receipt mismatch");
            Console.WriteLine("{\"method\":\"Preview\",\"dispid\":" + method + ",\"result\":\"" + receipt + "\",\"unknown\":\"0x" + hr.ToString("X8") + "\"}");
        } finally {
            VariantClear(result);
            Marshal.FreeCoTaskMem(result);
            Marshal.FreeCoTaskMem(wrong);
            Marshal.FreeCoTaskMem(name);
            Marshal.Release(disp);
        }
    }

    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string klass,string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr LoadLibrary(string path);
    const string JAB = "windowsaccessbridge-64.dll";
    [DllImport(JAB)] static extern void Windows_run();
    [DllImport(JAB)] static extern bool isJavaWindow(IntPtr h);
    [DllImport(JAB)] static extern bool getAccessibleContextFromHWND(IntPtr h,out int vm,out long context);
    [DllImport(JAB)] static extern bool getAccessibleContextInfo(int vm,long context,IntPtr info);
    [DllImport(JAB)] static extern long getAccessibleChildFromContext(int vm,long context,int i);
    [DllImport(JAB)] static extern void releaseJavaObject(int vm,long context);

    // Layout from the installed x64 JDK's include/win32/bridge/AccessBridgePackages.h.
    static bool HasAction(int vm,long context,string expected,int depth) {
        IntPtr info = Marshal.AllocHGlobal(8192);
        try {
            if (!getAccessibleContextInfo(vm,context,info)) return false;
            string name = Marshal.PtrToStringUni(info);
            string role = Marshal.PtrToStringUni(IntPtr.Add(info,(2*1024+256)*2));
            int n = Marshal.ReadInt32(info,6144+4);
            bool action = Marshal.ReadInt32(info,6144+28) != 0;
            if (name == expected && role == "push button" && action) return true;
            if (depth > 10 || n < 0 || n > 10) return false;
            for (int i=0;i<n;i++) {
                long child = getAccessibleChildFromContext(vm,context,i);
                if (child != 0 && HasAction(vm,child,expected,depth+1)) return true;
            }
            return false;
        } finally { Marshal.FreeHGlobal(info); releaseJavaObject(vm,context); }
    }

    static void CheckJava(IntPtr handle,string op,string lib) {
        if (LoadLibrary(lib) == IntPtr.Zero) throw new Exception("JAB load error");
        Windows_run();
        var watch = Stopwatch.StartNew();
        while(watch.ElapsedMilliseconds < 7500) {
            Application.DoEvents();
            Thread.Sleep(35);
            int vm;
            long ctx;
            if (isJavaWindow(handle) && getAccessibleContextFromHWND(handle,out vm,out ctx)
                && HasAction(vm,ctx,"Preview-" + op,0)) {
                Console.WriteLine("{\"role\":\"push button\",\"accessibleAction\":true,\"name\":\"Preview-" + op + "\",\"invocations\":0}");
                return;
            }
        }
        throw new Exception("JAB unavailable or wrong child");
    }

    static void CheckUIA(IntPtr handle, string op, int process) {
        AutomationElement root = AutomationElement.FromHandle(handle);
        if (root.Current.ProcessId != process) throw new Exception("foreign window");
        var button = root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.NameProperty,"Preview-" + op));
        if (button == null || button.Current.ProcessId != process || button.Current.ControlType != ControlType.Button)
            throw new Exception("expected fixture button");
        ((InvokePattern)button.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
        for(int i=0;i<50;i++) {
            Thread.Sleep(40);
            if (button.Current.Name == "Previewed-" + op) {
                Console.WriteLine("{\"role\":\"button\",\"pattern\":\"Invoke\",\"after\":\"Previewed-" + op + "\",\"invocations\":1}");
                return;
            }
        }
        throw new Exception("unknown, no retry");
    }

    [STAThread]
    public static int Main(string[] args) {
        try {
            string op = args[1];
            if (!System.Text.RegularExpressions.Regex.IsMatch(op,"^[a-f0-9]{32}$")) throw new Exception("operation id");
            if (args[0]=="form") { Application.Run(new TestForm(op)); return 0; }
            if (args[0]=="com") { CheckCom(op); return 0; }
            int pid = int.Parse(args[2]);
            for(int i=0;i<160;i++) {
                IntPtr handle = FindWindow(null,"Synthetic-" + op);
                int owner;
                if(handle != IntPtr.Zero && GetWindowThreadProcessId(handle, out owner) != 0 && owner == pid) {
                    if(args[0]=="java") CheckJava(handle,op,args[3]);
                    else if(args[0]=="uia") CheckUIA(handle,op,pid);
                    else throw new Exception("wrong mode");
                    return 0;
                }
                Thread.Sleep(45);
            }
            throw new Exception("fixture window missing");
        } catch(Exception e) { Console.Error.WriteLine(e.Message); return 1; }
    }
}
