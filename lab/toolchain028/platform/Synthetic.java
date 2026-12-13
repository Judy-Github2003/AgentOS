import java.nio.file.Path;
import javax.swing.*;
import jdk.jfr.*;

public final class Synthetic {
    @Name("agentos.synthetic.Decision")
    @StackTrace(false)
    static final class Decision extends Event {
        public String operation;
        public String request;
        public String result;
    }

    public static void main(String[] args) throws Exception {
        String id = args[0];
        if (!id.matches("[a-f0-9]{32}")) throw new IllegalArgumentException();
        if (args[1].equals("record")) {
            try (Recording r = new Recording()) {
                r.enable(Decision.class).withoutStackTrace();
                r.start();
                int commits = 0;
                for (int i = 0; i < 2; i++) {
                    Decision ev = new Decision();
                    ev.operation = id;
                    ev.request = "request-" + i;
                    ev.result = commits == 0 ? "accepted" : "duplicate";
                    if (commits == 0) commits++;
                    ev.commit();
                }
                r.stop();
                r.dump(Path.of("synthetic.jfr"));
                System.out.println(commits);
            }
            return;
        }
        // A separate, non-activating Swing window. No changes to accessibility.properties.
        SwingUtilities.invokeAndWait(() -> {
            JFrame window = new JFrame("Synthetic-" + id);
            window.setUndecorated(true);
            window.setType(java.awt.Window.Type.UTILITY);
            window.setAutoRequestFocus(false);
            window.setFocusableWindowState(false);
            JButton button = new JButton("Preview-" + id);
            window.add(button);
            window.pack();
            window.setLocation(-31000, -31000);
            window.setVisible(true);
            Timer t = new Timer(22000, event -> {
                window.dispose();
                System.exit(0);
            });
            t.setRepeats(false);
            t.start();
        });
    }
}
