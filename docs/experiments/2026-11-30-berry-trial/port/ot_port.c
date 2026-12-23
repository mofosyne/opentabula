/* Replaces Berry's default/be_port.c: no files, no console input. Berry's `open`
 * stays registered whatever BE_USE_FILE_SYSTEM says, so it must fail here. */
#include <stddef.h>

#include "be_sys.h"
#include "berry.h"

void ot_berry_print(const char *buffer, size_t length);

BERRY_API void be_writebuffer(const char *buffer, size_t length) { ot_berry_print(buffer, length); }
BERRY_API char *be_readstring(char *buffer, size_t size) {
    (void)buffer;
    (void)size;
    return NULL;
}

void *be_fopen(const char *filename, const char *modes) {
    (void)filename;
    (void)modes;
    return NULL;
}
int be_fclose(void *hfile) { (void)hfile; return -1; }
size_t be_fwrite(void *hfile, const void *buffer, size_t length) { (void)hfile; (void)buffer; (void)length; return 0; }
size_t be_fread(void *hfile, void *buffer, size_t length) { (void)hfile; (void)buffer; (void)length; return 0; }
char *be_fgets(void *hfile, void *buffer, int size) { (void)hfile; (void)buffer; (void)size; return NULL; }
int be_fseek(void *hfile, long offset) { (void)hfile; (void)offset; return -1; }
long int be_ftell(void *hfile) { (void)hfile; return -1; }
long int be_fflush(void *hfile) { (void)hfile; return -1; }
size_t be_fsize(void *hfile) { (void)hfile; return 0; }
