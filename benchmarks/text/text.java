import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.ArrayList;
class text {
  public static void main(String[] args) throws Exception {
    String text = Files.readString(Path.of(args[0]), StandardCharsets.ISO_8859_1);
    long found = 0;
    for (int at = text.indexOf("the"); at >= 0; at = text.indexOf("the", at + 1)) found++;
    System.out.println(found);
    System.out.println(text.replace("an", "the").length());
    var words = new ArrayList<String>();
    String part = text.substring(0, 20000000);
    int from = 0;
    for (int at; (at = part.indexOf(' ', from)) >= 0; from = at + 1) words.add(part.substring(from, at));
    words.add(part.substring(from));
    int longest = 0;
    for (String word : words) longest = Math.max(longest, word.length());
    System.out.println(words.size());
    System.out.println(longest);
  }
}
