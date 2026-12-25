// Part of apps that have files of their own. Finder starts every app in `/`, where the program would look for them in vain.
// So it goes to where they are, and finds them by the same path as after `amy run` in its folder. GLFW does this too, see
// `changeToResourcesDirectory` in its `cocoa_init.m`. Started by someone who is elsewhere, it stays there.
extern int _NSGetExecutablePath(char *path, unsigned *size);
extern char *getcwd(char *path, unsigned long size);
extern int chdir(const char *path);
extern char *strrchr(const char *text, int letter);
extern char *strcpy(char *to, const char *from);

__attribute__((constructor)) static void amy_start(void) {
    char path[4096], root[2];
    unsigned size = sizeof path - sizeof "/Resources";
    // There is only room for `/`.
    if (!getcwd(root, sizeof root) || _NSGetExecutablePath(path, &size)) return;
    // It is `Contents/MacOS/Counter`, and they are in `Contents/Resources`.
    *strrchr(path, '/') = 0;
    char *folder = strrchr(path, '/');
    if (!folder) return;
    strcpy(folder, "/Resources");
    chdir(path);
}
