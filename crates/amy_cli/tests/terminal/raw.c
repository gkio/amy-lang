/* What the state of a terminal should become, according to the headers of the system: reads one from standard input
   and writes it changed. Also checks the numbers that std/terminal/system.*.amy has. */
#include <stdio.h>
#include <sys/ioctl.h>
#include <termios.h>
int main(void) {
  struct termios state;
  if (fread(&state, sizeof state, 1, stdin) != 1) return 1;
  state.c_iflag &= ~(tcflag_t)(IGNBRK | BRKINT | PARMRK | ISTRIP | INLCR | IGNCR | ICRNL | IXON);
  state.c_lflag &= ~(tcflag_t)(ECHO | ECHONL | ICANON | ISIG | IEXTEN);
  state.c_cflag = (state.c_cflag & ~(tcflag_t)(CSIZE | PARENB)) | CS8;
  state.c_cc[VMIN] = 1;
  state.c_cc[VTIME] = 0;
  fwrite(&state, sizeof state, 1, stdout);
  fprintf(stderr, "%zu 0x%lx %d %d", sizeof state, (unsigned long)TIOCGWINSZ, TCIFLUSH, TCSANOW);
  return 0;
}
