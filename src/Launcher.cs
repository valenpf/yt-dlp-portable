using System;
using System.IO;
using System.Management.Automation;
using System.Management.Automation.Runspaces;
using System.Threading;
using System.Reflection;
using System.Windows.Forms;

internal static class Launcher
{
    [STAThread]
    static int Main(string[] args)
    {
        bool check = args.Length == 1 && args[0] == "--self-test";
        try
        {
            var root = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "YT-DLP Portable Data");
            Directory.CreateDirectory(root);
            using (var reader = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream("app.ps1")))
            using (var runspace = RunspaceFactory.CreateRunspace())
            using (var shell = PowerShell.Create())
            {
                runspace.ApartmentState = ApartmentState.STA;
                runspace.ThreadOptions = PSThreadOptions.UseCurrentThread;
                runspace.Open();
                shell.Runspace = runspace;
                shell.AddScript(reader.ReadToEnd()).AddParameter("DataDir", root).AddParameter("SelfTest", check);
                shell.Invoke();
                if (shell.HadErrors) throw new Exception(shell.Streams.Error[0].ToString());
            }
            return 0;
        }
        catch (Exception error)
        {
            if (check) Console.Error.WriteLine(error);
            else MessageBox.Show(error.Message, "YT-DLP Portable", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }
}
