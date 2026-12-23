import java.nio.file.*;
class wc {
  public static void main(String[] args) throws Exception {
    byte[] text = Files.readAllBytes(Path.of(args[0]));
    long lines = 0, words = 0;
    boolean inWord = false;
    for (byte b : text) {
      if (b == '\n') lines++;
      boolean space = b == ' ' || (b >= 9 && b <= 13);
      if (inWord && space) words++;
      inWord = !space;
    }
    if (inWord) words++;
    System.out.println(lines + " " + words + " " + text.length + " " + args[0]);
  }
}
