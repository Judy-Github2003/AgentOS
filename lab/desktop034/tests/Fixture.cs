// Compile with .NET Framework csc.exe /codepage:65001 /target:winexe /r:System.Windows.Forms.dll
// /r:System.Drawing.dll Fixture.cs. Run in a fresh, private working directory.
using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;

internal sealed class Fixture : Form
{
    private readonly StreamWriter ledger;
    private readonly Timer reveal = new Timer { Interval = 350 };
    private readonly Timer expire = new Timer { Interval = 120000 };
    private CheckBox alpha;
    private const int NoActivate = 0x08000000;

    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get {
            CreateParams cp = base.CreateParams;
            cp.ExStyle |= NoActivate;
            return cp;
        }
    }

    private CheckBox Toggle(string id, int x) {
        CheckBox box = new CheckBox {
            Name = id, AccessibleName = id, Text = (id == "Alpha" ? "跟踪库存" : "允许预订"),
            Bounds = new Rectangle(x, 74, 174, 30), TabStop = false
        };
        box.CheckedChanged += delegate { ledger.WriteLine(id + ":" + box.Checked.ToString()); };
        Controls.Add(box);
        return box;
    }

    private Button ActionButton(string id, int x, int y) {
        Button button = new Button {
            Name = id, AccessibleName = id, Text = id == "Twin" ? "选择批次" : id == "Finish" ? "完成录入" : id=="Receipt" ? "查看回执" : id=="Replace" ? "重建选项" : "模拟丢失",
            FlatStyle = FlatStyle.Flat, BackColor = Color.FromArgb(235,242,253),ForeColor = Color.FromArgb(31,68,117),
            Bounds = new Rectangle(x, y, 174, 34), TabStop = false
        };
        button.FlatAppearance.BorderSize = 0;
        if (id=="Finish") {
            button.BackColor = Color.FromArgb(49,87,221);
            button.ForeColor = Color.White;
        }
        button.Click += delegate { ledger.WriteLine(id); };
        Controls.Add(button);
        return button;
    }

    protected override void OnPaint(PaintEventArgs e) {
        base.OnPaint(e);
        using (Font title = new Font("Microsoft YaHei UI", 19, FontStyle.Bold, GraphicsUnit.Pixel)) {
            TextRenderer.DrawText(e.Graphics, "库存录入", title, new Point(21, 16), ForeColor);
        }
        Color muted = Color.FromArgb(93,109,133);
        TextRenderer.DrawText(e.Graphics, "自动化验证用窗  /  使用独立测试数据", Font, new Point(21, 46), muted);
        TextRenderer.DrawText(e.Graphics, "商品编码", Font, new Point(21, 262), ForeColor);
        TextRenderer.DrawText(e.Graphics, "库存只读值", Font, new Point(21, 304), ForeColor);
        TextRenderer.DrawText(e.Graphics, "校验字段", Font, new Point(21, 346), ForeColor);
    }

    private Fixture(StreamWriter writer) {
        ledger = writer;
        Text = "AgentOS · 隔离验证"; ShowIcon = false;
        AutoScaleMode = AutoScaleMode.None;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.Manual;
        ShowInTaskbar = false;
        TopMost = false;
        BackColor = Color.White;
        Font = new Font("Microsoft YaHei UI", 14, FontStyle.Regular, GraphicsUnit.Pixel); ForeColor = Color.FromArgb(25,38,58);
        ClientSize = new Size(408, 404);
        Rectangle screen = Screen.PrimaryScreen.WorkingArea;
        Location = new Point(Math.Max(screen.Left, screen.Left + 80),
                             Math.Max(screen.Top, screen.Top + 130));
        alpha = Toggle("Alpha", 24);
        Toggle("Beta", 210);
        ActionButton("Twin", 24, 114);
        ActionButton("Twin", 210, 114);
        Button finish = ActionButton("Finish", 24, 158);
        ActionButton("Drop", 210, 158);
        Button replace = ActionButton("Replace", 24, 202);
        Button receipt = ActionButton("Receipt", 210, 202);
        receipt.Visible = false;

        var item=new TextBox {Name="ProductCode",AccessibleName="SKU @ Token",Bounds=new Rectangle(119,260,265,28)};
        item.TextChanged+=delegate { ledger.WriteLine("SKU:"+item.Text.Length.ToString()); };
        Controls.Add(item);
        Controls.Add(new TextBox {Name="ReadOnly",AccessibleName="固定库存",ReadOnly=true,Bounds=new Rectangle(119,302,265,28)});
        Controls.Add(new TextBox {Name="WindowsPassword",AccessibleName="Guard",UseSystemPasswordChar=true,Bounds=new Rectangle(119,344,265,28)});
        if (Environment.GetEnvironmentVariable("AOS_FIXTURE_DELAY") == "1") reveal.Interval = 1700;
        finish.Click += delegate { reveal.Start(); };
        reveal.Tick += delegate { reveal.Stop(); receipt.Visible = true; };
        replace.Click += delegate {
            Controls.Remove(alpha);
            alpha.Dispose();
            alpha = Toggle("Alpha", 24);
            alpha.CreateControl();
        };
        expire.Tick += delegate { expire.Stop(); Close(); };
        Shown += delegate {
            expire.Start();
            using (FileStream file = new FileStream("hwnd.txt", FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                byte[] ascii = Encoding.ASCII.GetBytes(Handle.ToInt64().ToString(CultureInfo.InvariantCulture));
                file.Write(ascii, 0, ascii.Length);
            }
        };
        FormClosed += delegate { reveal.Dispose(); expire.Dispose(); };
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint tid);
    [System.Runtime.InteropServices.DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [System.Runtime.InteropServices.DllImport("user32.dll",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
    static extern bool GetUserObjectInformation(IntPtr h,int index,StringBuilder data,int size,out int needed);
    static bool IsTestDesktop(){
        var expected=Environment.GetEnvironmentVariable("AGENTOS_TEST_DESKTOP");
        var name=new StringBuilder(256);int needed;
        return expected!=null && expected.StartsWith("AgentOS-Test-") &&
          GetUserObjectInformation(GetThreadDesktop(GetCurrentThreadId()),2,name,name.Capacity*2,out needed) &&
          String.Equals(expected,name.ToString(),StringComparison.OrdinalIgnoreCase);
    }
    [STAThread]
    private static int Main() {
        if (!IsTestDesktop()) {Console.Error.WriteLine("Start the fixture through Isolated.exe.");return 9;}
        if (File.Exists("ledger.txt") || File.Exists("hwnd.txt")) return 2;
        SetProcessDPIAware();
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using (FileStream file = new FileStream("ledger.txt", FileMode.CreateNew, FileAccess.Write, FileShare.Read))
        using (StreamWriter writer = new StreamWriter(file, new UTF8Encoding(false))) {
            writer.AutoFlush = true;
            using (Fixture form = new Fixture(writer)) { Application.Run(form); }
        }
        return 0;
    }
}
