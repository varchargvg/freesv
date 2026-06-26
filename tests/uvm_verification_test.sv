// Forward typedef declaration
typedef class MyUvmDriver;

typedef enum {
    INIT,
    RUNNING,
    DONE
} state_t;

typedef struct {
    int packet_type;
    int payload;
} info_t;

// Package wrapping
package uvm_pkg;
    // Base class qualifiers
    virtual class uvm_object;
        string name;
        function void print_name();
            $display("uvm_object: name = %s", name);
        endfunction
    endclass

    class uvm_component extends uvm_object;
        function void build_phase();
            $display("uvm_component: build_phase execution");
        endfunction
        
        function void run_phase();
            $display("uvm_component: run_phase execution");
        endfunction

        function void report_phase();
            $display("uvm_component: report_phase execution");
        endfunction
    endclass

    class uvm_driver extends uvm_component;
        function void build_phase();
            super.build_phase();
            $display("uvm_driver: build_phase execution");
        endfunction
    endclass
endpackage

import uvm_pkg::*;

// Interface Definition with Modports
interface dut_if;
    logic clk;
    logic [7:0] data;
    logic valid;

    modport DRIVER (output clk, data, valid);
endinterface

// Parameterized Base Sequence Item
class Packet #(type T = int);
    rand int id;
    rand int data;
    
    constraint c_id_range {
        id >= 10;
        id <= 20;
    }

    // Using SV 'inside' operator for constraint ranges
    constraint c_data_range {
        data inside {[100:120]};
    }
    
    task print_info(string prefix);
        $display("%v Packet: id = %d, data = %d", prefix, id, data);
    endtask
endclass

// Subclass adding constraints and fields
class SpecialPacket extends Packet;
    rand int special_flag;

    constraint c_flag {
        special_flag == 1;
    }

    task print_info(string prefix);
        $display("%v SpecialPacket: id = %d, data = %d, special_flag = %d", prefix, id, data, special_flag);
    endtask
endclass

covergroup PacketCoverage;
    cp_id: coverpoint spec_pkt.id {
        bins low = {[10:15]};
        bins high = {[16:20]};
    }
    cp_data: coverpoint spec_pkt.data {
        bins low = {[100:110]};
        bins high = {[111:120]};
    }
    cross cp_id, cp_data;
endgroup

// Subclass inheriting base UVM classes
class MyUvmDriver extends uvm_driver;
    int packet_id;
    bit active;
    event packet_ready;
    Packet pkt;
    
    // Virtual interface declaration to connect the testbench to DUT
    virtual dut_if vif;

    // Declared as class members so the compiler/VM registers their types for casting
    Packet base_pkt;
    SpecialPacket spec_pkt;
    SpecialPacket spec_pkt_cast;
    int cast_success;
    PacketCoverage cov;
    int dynamic_arr[];
    int queue_q[$];
    int assoc_arr[string];

    info_t my_info;
    state_t my_state;
    mailbox mb;
    int mb_item;
    string test_str;
    string str_res;
    int char_code;

    function void build_phase();
        // Super call resolution
        super.build_phase();
        
        packet_id = 100;
        active = 1;

        // 0.1 Associative Array Parity Verification
        assoc_arr["key_one"] = 1001;
        assoc_arr["key_two"] = 2002;
        assert (assoc_arr.size() == 2) else $display("Assertion failed: assoc_arr.size() != 2");
        assert (assoc_arr.exists("key_one") == 1) else $display("Assertion failed: assoc_arr.exists(\"key_one\") != 1");
        assert (assoc_arr["key_one"] == 1001) else $display("Assertion failed: assoc_arr[\"key_one\"] != 1001");
        
        assoc_arr.delete("key_one");
        assert (assoc_arr.exists("key_one") == 0) else $display("Assertion failed: assoc_arr.exists(\"key_one\") != 0");
        assert (assoc_arr.size() == 1) else $display("Assertion failed: assoc_arr.size() != 1");
        
        $display("MyUvmDriver: Associative arrays verified successfully!");

        // 0.2 Dynamic Array & Queue Parity Verification
        dynamic_arr = new[5];
        assert (dynamic_arr.size() == 5) else $display("Assertion failed: dynamic_arr.size() != 5");
        
        dynamic_arr[2] = 42;
        assert (dynamic_arr[2] == 42) else $display("Assertion failed: dynamic_arr[2] != 42");

        queue_q.push_back(10);
        queue_q.push_back(20);
        queue_q.push_front(5);
        assert (queue_q.size() == 3) else $display("Assertion failed: queue_q.size() != 3");

        assert (queue_q.pop_front() == 5) else $display("Assertion failed: queue_q.pop_front() != 5");
        assert (queue_q.pop_back() == 20) else $display("Assertion failed: queue_q.pop_back() != 20");
        assert (queue_q.size() == 1) else $display("Assertion failed: queue_q.size() != 1");

        queue_q.insert(0, 15);
        assert (queue_q[0] == 15) else $display("Assertion failed: queue_q[0] != 15");

        queue_q.delete();
        assert (queue_q.size() == 0) else $display("Assertion failed: queue_q.size() != 0");
        
        $display("MyUvmDriver: Dynamic arrays and queue methods verified successfully!");

        // 0.3 Struct Verification
        assert (my_info != null) else $display("Assertion failed: my_info is null");
        my_info.packet_type = 5;
        my_info.payload = 99;
        assert (my_info.packet_type == 5) else $display("Assertion failed: packet_type != 5");
        assert (my_info.payload == 99) else $display("Assertion failed: payload != 99");
        $display("MyUvmDriver: Struct verification successful!");

        // 0.4 Enum Verification
        my_state = RUNNING;
        assert (my_state == RUNNING) else $display("Assertion failed: my_state != RUNNING");
        $display("MyUvmDriver: Enum verification successful!");

        // 0.5 Mailbox Verification
        mb = new();
        mb.put(123);
        assert (mb.num() == 1) else $display("Assertion failed: mb.num() != 1");
        mb.get(mb_item);
        assert (mb_item == 123) else $display("Assertion failed: mb_item != 123");
        
        mb.put(456);
        mb.peek(mb_item);
        assert (mb_item == 456) else $display("Assertion failed: peek mb_item != 456");
        assert (mb.num() == 1) else $display("Assertion failed: mb.num() != 1 after peek");
        
        assert (mb.try_get(mb_item) == 1) else $display("Assertion failed: try_get != 1");
        assert (mb_item == 456) else $display("Assertion failed: try_get mb_item != 456");
        
        assert (mb.try_put(789) == 1) else $display("Assertion failed: try_put != 1");
        mb.get(mb_item);
        assert (mb_item == 789) else $display("Assertion failed: mb_item != 789 after try_put");
        $display("MyUvmDriver: Mailbox verification successful!");

        // 0.6 String Native Methods Verification
        test_str = "HelloWorld";
        str_res = test_str.tolower();
        assert (str_res == "helloworld") else $display("Assertion failed: tolower != helloworld");
        
        str_res = test_str.toupper();
        assert (str_res == "HELLOWORLD") else $display("Assertion failed: toupper != HELLOWORLD");
        
        str_res = test_str.substr(1, 4);
        assert (str_res == "ello") else $display("Assertion failed: substr != ello");
        
        char_code = test_str.getc(5);
        assert (char_code == 87) else $display("Assertion failed: getc(5) != 87");
        
        test_str.putc(5, 119); // 'w'
        assert (test_str == "Helloworld") else $display("Assertion failed: putc failed, got: %s", test_str);
        $display("MyUvmDriver: String native methods verification successful!");
        
        // Connect the virtual interface from the global scope
        vif = vif_global;
        if (vif != null) begin
            $display("MyUvmDriver: Virtual interface connected successfully!");
            vif.clk = 0;
            vif.data = 0;
            vif.valid = 0;
        end else begin
            $display("MyUvmDriver: ERROR - Virtual interface connection failed!");
        end

        // 1. Static UVM Factory creation & Dynamic Casting verification
        spec_pkt = SpecialPacket::create();
        spec_pkt.id = 15;
        spec_pkt.data = 110;
        spec_pkt.special_flag = 1;
        
        // Assign subclass handle to base class handle
        base_pkt = spec_pkt;
        
        // Perform dynamic casting ($cast) back to subclass
        cast_success = $cast(spec_pkt_cast, base_pkt);
        
        // Immediate Assertion: Verify dynamic casting success
        assert (cast_success == 1) else $display("MyUvmDriver: ERROR - Dynamic Cast ($cast) failed!");
        
        // Print information through the casted handle
        if (cast_success == 1) begin
            spec_pkt_cast.print_info("CASTED_OK");
        end

        // Instantiate covergroup and sample initial values
        cov = new();
        cov.sample();
        
        // 2. Randomized object with complex constraints (solver integration)
        if (spec_pkt.randomize() == 1) begin
            $display("MyUvmDriver: SpecialPacket randomization successful!");
            spec_pkt.print_info("RANDOMIZED");
        end else begin
            $display("MyUvmDriver: ERROR - SpecialPacket randomization failed!");
        end

        // Sample randomized values
        cov.sample();

        // Immediate Assertion: Verify randomized values satisfy constraints
        assert (spec_pkt.id >= 10 && spec_pkt.id <= 20) else $display("Assertion failed: id is out of bounds!");
        assert (spec_pkt.data >= 100 && spec_pkt.data <= 120) else $display("Assertion failed: data is out of bounds!");

        // Drive initial values to interface
        if (vif != null) begin
            vif.data = spec_pkt.data;
            vif.valid = 1;
            $display("MyUvmDriver: Driving randomized data to interface (data=%d)", vif.data);
        end
        
        #5;
        if (active == 1) begin
            $display("MyUvmDriver: active is true! Starting packet stream...");
            fork
                begin
                    $display("Thread 2: Waiting for event packet_ready");
                    @packet_ready;
                    $display("Thread 2: Received event packet_ready!");
                    for (int i = 0; i < 3; i = i + 1) begin
                        #10;
                        packet_id = packet_id + 1;
                        $display("MyUvmDriver: Sent packet_id = %d", packet_id);
                        if (vif != null) begin
                            vif.clk = ~vif.clk;
                            vif.data = packet_id;
                            $display("MyUvmDriver: Clock toggled via virtual interface, vif.data=%d", vif.data);
                        end
                    end
                end
                begin
                    #15;
                    $display("Thread 1: Triggering event packet_ready");
                    -> packet_ready;
                end
                begin
                    ##1;
                    $display("Thread 3: Waited ##1 clock cycle delay!");
                    ##2;
                    $display("Thread 3: Waited ##2 clock cycle delays!");
                end
            join
        end else begin
            $display("MyUvmDriver: active is false! Setting packet_id to 0...");
            packet_id = 0;
        end
        $display("MyUvmDriver: build_phase completed, final packet_id = %d", packet_id);
    endfunction

    function void run_phase();
        super.run_phase();
        $display("MyUvmDriver: run_phase completed!");
    endfunction

    function void report_phase();
        super.report_phase();
        $display("MyUvmDriver: report_phase completed!");
    endfunction
endclass

module top;
    initial begin
        dut_if my_if;
        $display("Simulation TOP started!");
        
        // Instantiate the interface class
        my_if = dut_if::create();
        my_if.clk = 0;
        my_if.data = 0;
        my_if.valid = 0;
        
        // Pass virtual interface reference via global variable
        vif_global = my_if;
        
        run_test("MyUvmDriver");
        
        $display("Simulation TOP complete! Final interface values: clk=%d, data=%d, valid=%d", my_if.clk, my_if.data, my_if.valid);
    end
endmodule
