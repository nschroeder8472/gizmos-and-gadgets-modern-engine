// Export decompiled C of every function to a single file.
// Optional second argument: a file of "seg:off" entry points (overlay entries) that
// auto-analysis cannot find; they are disassembled and made functions first.
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import java.io.*;
import java.nio.file.*;

public class ExportDecomp extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        String out = args.length > 0 ? args[0] : "decomp.c";
        if (args.length > 1) {
            int made = 0;
            for (String line : Files.readAllLines(Paths.get(args[1]))) {
                line = line.trim();
                if (line.isEmpty()) continue;
                Address a = toAddr(line);
                if (getFunctionAt(a) != null) continue;
                disassemble(a);
                if (createFunction(a, null) != null) made++;
            }
            analyzeChanges(currentProgram);
            println("seeded " + made + " functions");
        }
        DecompInterface di = new DecompInterface();
        di.openProgram(currentProgram);
        try (PrintWriter pw = new PrintWriter(new FileWriter(out))) {
            FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
            int n = 0;
            while (it.hasNext() && !monitor.isCancelled()) {
                Function f = it.next();
                DecompileResults r = di.decompileFunction(f, 60, monitor);
                pw.println("// ==== " + f.getEntryPoint() + " " + f.getName());
                if (r != null && r.decompileCompleted()) pw.println(r.getDecompiledFunction().getC());
                else pw.println("// decompile failed");
                n++;
            }
            println("exported " + n + " functions");
        }
    }
}
