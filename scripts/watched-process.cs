using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public sealed class VnLogTail
{
    private readonly string path;
    private readonly Decoder decoder = new UTF8Encoding(false).GetDecoder();
    private readonly StringBuilder partial = new StringBuilder();
    private long position;

    public VnLogTail(string path)
    {
        this.path = path;
    }

    public string[] ReadNewLines(bool flush)
    {
        if (File.Exists(path))
        {
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                if (stream.Length > position)
                {
                    stream.Seek(position, SeekOrigin.Begin);
                    var bytes = new byte[stream.Length - position];
                    int read = stream.Read(bytes, 0, bytes.Length);
                    position += read;
                    var chars = new char[decoder.GetCharCount(bytes, 0, read)];
                    decoder.GetChars(bytes, 0, read, chars, 0);
                    partial.Append(chars);
                }
            }
        }
        var lines = new List<string>();
        var text = partial.ToString();
        int start = 0;
        int newline;
        while ((newline = text.IndexOf('\n', start)) >= 0)
        {
            lines.Add(text.Substring(start, newline - start).TrimEnd('\r'));
            start = newline + 1;
        }
        partial.Clear();
        partial.Append(text, start, text.Length - start);
        if (flush && partial.Length > 0)
        {
            lines.Add(partial.ToString().TrimEnd('\r'));
            partial.Clear();
        }
        return lines.ToArray();
    }
}

public sealed class VnProcessJob : IDisposable
{
    private const int BasicProcessIdList = 3;
    private const int ExtendedLimitInformation = 9;
    private const uint KillOnJobClose = 0x2000;

    [StructLayout(LayoutKind.Sequential)]
    private struct BasicLimit
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize;
        public UIntPtr MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct IoCounters
    {
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExtendedLimit
    {
        public BasicLimit Basic;
        public IoCounters Io;
        public UIntPtr ProcessMemoryLimit;
        public UIntPtr JobMemoryLimit;
        public UIntPtr PeakProcessMemoryUsed;
        public UIntPtr PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern IntPtr CreateJobObject(IntPtr attributes, string name);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(IntPtr job, int infoClass, ref ExtendedLimit info, int length);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(IntPtr job, int infoClass, out ExtendedLimit info, int length, IntPtr returned);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(IntPtr job, int infoClass, IntPtr info, int length, IntPtr returned);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateJobObject(IntPtr job, uint exitCode);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr handle);

    private IntPtr handle;

    public VnProcessJob(IntPtr process)
    {
        handle = CreateJobObject(IntPtr.Zero, null);
        if (handle == IntPtr.Zero) throw new Win32Exception();
        var limits = new ExtendedLimit();
        limits.Basic.LimitFlags = KillOnJobClose;
        if (!SetInformationJobObject(handle, ExtendedLimitInformation, ref limits, Marshal.SizeOf(typeof(ExtendedLimit)))) throw new Win32Exception();
        if (!AssignProcessToJobObject(handle, process)) throw new Win32Exception();
    }

    public int[] ProcessIds()
    {
        if (handle == IntPtr.Zero) return new int[0];
        const int capacity = 1024;
        int size = 8 + IntPtr.Size * capacity;
        IntPtr buffer = Marshal.AllocHGlobal(size);
        try
        {
            if (!QueryInformationJobObject(handle, BasicProcessIdList, buffer, size, IntPtr.Zero)) return new int[0];
            int count = Marshal.ReadInt32(buffer, 4);
            var ids = new int[count];
            for (int i = 0; i < count; i++) ids[i] = (int)Marshal.ReadIntPtr(buffer, 8 + i * IntPtr.Size).ToInt64();
            return ids;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    public long PeakMemoryBytes()
    {
        ExtendedLimit info;
        if (handle == IntPtr.Zero || !QueryInformationJobObject(handle, ExtendedLimitInformation, out info, Marshal.SizeOf(typeof(ExtendedLimit)), IntPtr.Zero)) return 0;
        return (long)info.PeakJobMemoryUsed.ToUInt64();
    }

    public void Dispose()
    {
        if (handle == IntPtr.Zero) return;
        TerminateJobObject(handle, 1);
        CloseHandle(handle);
        handle = IntPtr.Zero;
    }
}
