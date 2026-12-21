// Compile with .NET Framework csc.exe /target:winexe /r:System.Windows.Forms.dll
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
            Name = id, AccessibleName = id, Text = id,
            Bounds = new Rectangle(x, 10, 126, 30), TabStop = false
        };
        box.CheckedChanged += delegate { ledger.WriteLine(id + ":" + box.Checked.ToString()); };
        Controls.Add(box);
        return box;
    }

    private Button ActionButton(string id, int x, int y) {
        Button button = new Button {
            Name = id, AccessibleName = id, Text = id,
            Bounds = new Rectangle(x, y, 126, 32), TabStop = false
        };
        button.Click += delegate { ledger.WriteLine(id); };
        Controls.Add(button);
        return button;
    }

    private Fixture(StreamWriter writer) {
        ledger = writer;
        Text = "AgentOS Desktop 034 Fixture";
        AutoScaleMode = AutoScaleMode.None;
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.Manual;
        ShowInTaskbar = false;
        TopMost = true;
        ClientSize = new Size(292, 176);
        Rectangle screen = Screen.PrimaryScreen.WorkingArea;
        Location = new Point(Math.Max(screen.Left, screen.Left + 80),
                             Math.Max(screen.Top, screen.Top + 130));
        alpha = Toggle("Alpha", 14);
        Toggle("Beta", 152);
        ActionButton("Twin", 14, 46);
        ActionButton("Twin", 152, 46);
        Button finish = ActionButton("Finish", 14, 88);
        ActionButton("Drop", 152, 88);
        Button replace = ActionButton("Replace", 14, 130);
        Button receipt = ActionButton("Receipt", 152, 130);
        receipt.Visible = false;

        finish.Click += delegate { reveal.Start(); };
        reveal.Tick += delegate { reveal.Stop(); receipt.Visible = true; };
        replace.Click += delegate {
            Controls.Remove(alpha);
            alpha.Dispose();
            alpha = Toggle("Alpha", 14);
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
    [STAThread]
    private static int Main() {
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
