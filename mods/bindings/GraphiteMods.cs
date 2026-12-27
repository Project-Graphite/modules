using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

namespace Graphite;

public sealed class Mods : IDisposable
{
    const string Library = "graphite_mods.dll";
    static readonly Heard Hear = (text, with) => ((Mods)GCHandle.FromIntPtr(with).Target).heard(Read(text));

    readonly Action<string> heard;
    readonly Host host;

    public Mods(string app, Action<string> heard)
    {
        this.heard = heard;
        var self = GCHandle.Alloc(this);
        host = graphite_mods_open(Write(app), Hear, GCHandle.ToIntPtr(self));
        host.Self = self;
        if (!host.IsInvalid) return;
        self.Free();
        throw new InvalidOperationException("The mods were not opened. The folder for them cannot be used, or the description of the app is not right.");
    }

    public static uint Api => graphite_mods_api();

    public bool Send(string request)
    {
        try
        {
            return graphite_mods_send(host, Write(request)) != 0;
        }
        catch (ObjectDisposedException)
        {
            return false;
        }
    }

    public void Dispose()
    {
        host.Dispose();
        host.Closed.Wait();
    }

    static byte[] Write(string text) => Encoding.UTF8.GetBytes(text + "\0");

    static string Read(IntPtr text)
    {
        var bytes = new byte[lstrlenA(text)];
        Marshal.Copy(text, bytes, 0, bytes.Length);
        return Encoding.UTF8.GetString(bytes);
    }

    sealed class Host : SafeHandleZeroOrMinusOneIsInvalid
    {
        public readonly ManualResetEventSlim Closed = new();
        public GCHandle Self;

        Host() : base(true) { }

        protected override bool ReleaseHandle()
        {
            graphite_mods_close(handle);
            Self.Free();
            Closed.Set();
            return true;
        }
    }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    delegate void Heard(IntPtr text, IntPtr with);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern Host graphite_mods_open(byte[] app, Heard heard, IntPtr with);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern byte graphite_mods_send(Host host, byte[] request);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern void graphite_mods_close(IntPtr host);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    static extern uint graphite_mods_api();

    [DllImport("kernel32.dll", ExactSpelling = true)]
    static extern int lstrlenA(IntPtr text);
}
