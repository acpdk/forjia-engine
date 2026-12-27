package engine.forja;

import android.content.res.AssetManager;
import android.os.Bundle;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import org.libsdl.app.SDLActivity;

/** Runs a game of the engine as if it were on a computer: with its files, arguments and output. */
public final class GameActivity extends SDLActivity {
    private static final String ARGUMENTS = "arguments.txt";
    private static final String GAME = "game";

    @Override
    protected void onCreate(Bundle state) {
        try {
            unpack();
            writeOutputTo(new File(getFilesDir(), "answer.json"));
        } catch (IOException | ErrnoException error) {
            throw new IllegalStateException("the files of the game cannot be written", error);
        }
        super.onCreate(state);
    }

    @Override
    protected String[] getLibraries() {
        return new String[] {"main"};
    }

    @Override
    protected String getMainFunction() {
        return "main";
    }

    /** An argument that names a file of the game becomes its place on the device. */
    @Override
    protected String[] getArguments() {
        List<String> arguments = new ArrayList<>();
        try {
            for (String argument : Files.readAllLines(new File(gameFolder(), ARGUMENTS).toPath())) {
                File file = new File(gameFolder(), argument);
                arguments.add(!argument.isEmpty() && file.exists() ? file.getPath() : argument);
            }
        } catch (IOException error) {
            throw new IllegalStateException("the game has no arguments", error);
        }
        return arguments.toArray(new String[0]);
    }

    private File gameFolder() {
        return new File(getFilesDir(), GAME);
    }

    /** The engine reads files, and those of a package are not files until they are copied. */
    private void unpack() throws IOException {
        copy(getAssets(), GAME, gameFolder());
    }

    private static void copy(AssetManager assets, String from, File to) throws IOException {
        String[] children = assets.list(from);
        if (children != null && children.length > 0) {
            Files.createDirectories(to.toPath());
            for (String child : children) {
                copy(assets, from + "/" + child, new File(to, child));
            }
            return;
        }
        try (InputStream source = assets.open(from)) {
            Files.copy(source, to.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING);
        }
    }

    /** The system throws away what a program prints. */
    private static void writeOutputTo(File file) throws ErrnoException {
        int flags = OsConstants.O_WRONLY | OsConstants.O_CREAT | OsConstants.O_TRUNC;
        Os.dup2(Os.open(file.getPath(), flags, 0600), OsConstants.STDOUT_FILENO);
    }
}
