#include <stdio.h>
#include <string.h>

int add_nums(int a, int b) {
    return a + b;
}

void print_hello() {
    printf("Hello from DPI-C!\n");
}

const char* get_message(const char* name) {
    static char buffer[256];
    snprintf(buffer, sizeof(buffer), "Hello, %s!", name);
    return buffer;
}
