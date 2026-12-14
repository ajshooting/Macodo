// Macodo のデーモンの起動役（SMAppService の BundleProgram）。
//
// SMAppService で登録したデーモンには、登録時の実行ファイルにもとづく起動条件（LWCR）が付き、
// Team ID の無い署名ではそれが実行ファイルのハッシュに結び付く。デーモン本体（macodod）を
// 作り直すたびに条件がずれて起動できなくなるのを避けるため、launchd にはこの小さな起動役を
// 起動させ、ここから同じフォルダの macodod に exec する（プロセスはそのまま入れ替わる）。
//
// **このファイルは原則として変更しない。** 変えると、入れ替え時に一度だけ起動条件の作り直しが要る
// （scripts/install-app.sh が自動でやり直す）。
#include <libgen.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(int argc, char *argv[]) {
    (void)argc;
    char self[PATH_MAX];
    uint32_t size = sizeof(self);
    char real[PATH_MAX];
    if (_NSGetExecutablePath(self, &size) != 0 || realpath(self, real) == NULL) {
        return 78; // EX_CONFIG
    }
    char target[PATH_MAX];
    snprintf(target, sizeof(target), "%s/macodod", dirname(real));
    argv[0] = target;
    execv(target, argv);
    perror("macodo-launcher: execv macodod");
    return 78;
}
