#pragma once

#include <stddef.h>
#include <stdint.h>

// Reserve one revision before dispatching the blocking check. Zero means busy.
uint64_t leap_example_begin(void);
void leap_example_cancel(uint64_t revision);

// Call once per reservation. The UTF-8 JSON input stays valid until return.
// Free the returned UTF-8 JSON string once, using leap_example_free.
char *leap_example_check(uint64_t revision, const uint8_t *input, size_t count);
void leap_example_free(char *reply);
#include <mach/mach.h>
#include <sys/resource.h>

typedef struct {
    uint64_t footprint;
    uint64_t peak;
    uint64_t cpu_us;
} ExampleUsage;

static inline ExampleUsage leap_example_usage(void) {
    task_vm_info_data_t vm = {0};
    mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
    struct rusage usage = {0};
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&vm, &n) != KERN_SUCCESS ||
        n < TASK_VM_INFO_REV3_COUNT || getrusage(RUSAGE_SELF, &usage) != 0) {
        return (ExampleUsage){0};
    }
    uint64_t cpu = (usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) * 1000000ULL
                 + usage.ru_utime.tv_usec + usage.ru_stime.tv_usec;
    return (ExampleUsage){vm.phys_footprint, (uint64_t)vm.ledger_phys_footprint_peak, cpu};
}
