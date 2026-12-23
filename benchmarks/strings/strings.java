import java.util.ArrayList;
class strings {
  public static void main(String[] args) {
    var words = new ArrayList<String>();
    for (int i = 0; i < 3000000; i++) words.add("user-" + i % 1000 + ":" + i);
    long bytes = 0, matches = 0;
    for (String word : words) {
      bytes += word.length();
      if (word.startsWith("user-42")) matches++;
    }
    System.out.println(bytes + " " + matches);
  }
}
