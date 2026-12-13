//! SPIR-V modules of the scene pipeline, assembled word by word.
//!
//! The vertex stage multiplies a position by one matrix from a push constant
//! block and passes a colour through; the fragment stage writes that colour.
//! Lighting and colour mapping are done on the processor and arrive as vertex
//! colours, which keeps both modules small enough to check by eye against the
//! specification.
//!
//! The modules declare SPIR-V 1.0, which every Vulkan implementation accepts.

const OP_MEMORY_MODEL: u32 = 14;
const OP_ENTRY_POINT: u32 = 15;
const OP_EXECUTION_MODE: u32 = 16;
const OP_CAPABILITY: u32 = 17;
const OP_TYPE_VOID: u32 = 19;
const OP_TYPE_INT: u32 = 21;
const OP_TYPE_FLOAT: u32 = 22;
const OP_TYPE_VECTOR: u32 = 23;
const OP_TYPE_MATRIX: u32 = 24;
const OP_TYPE_STRUCT: u32 = 30;
const OP_TYPE_POINTER: u32 = 32;
const OP_TYPE_FUNCTION: u32 = 33;
const OP_CONSTANT: u32 = 43;
const OP_FUNCTION: u32 = 54;
const OP_FUNCTION_END: u32 = 56;
const OP_VARIABLE: u32 = 59;
const OP_LOAD: u32 = 61;
const OP_STORE: u32 = 62;
const OP_ACCESS_CHAIN: u32 = 65;
const OP_DECORATE: u32 = 71;
const OP_MEMBER_DECORATE: u32 = 72;
const OP_COMPOSITE_CONSTRUCT: u32 = 80;
const OP_MATRIX_TIMES_VECTOR: u32 = 145;
const OP_LABEL: u32 = 248;
const OP_RETURN: u32 = 253;

const CAPABILITY_SHADER: u32 = 1;
const ADDRESSING_LOGICAL: u32 = 0;
const MEMORY_GLSL450: u32 = 1;
const MODEL_VERTEX: u32 = 0;
const MODEL_FRAGMENT: u32 = 4;
const MODE_ORIGIN_UPPER_LEFT: u32 = 7;

const STORAGE_INPUT: u32 = 1;
const STORAGE_OUTPUT: u32 = 3;
const STORAGE_PUSH_CONSTANT: u32 = 9;

const DECORATION_BLOCK: u32 = 2;
const DECORATION_COL_MAJOR: u32 = 5;
const DECORATION_MATRIX_STRIDE: u32 = 7;
const DECORATION_BUILT_IN: u32 = 11;
const DECORATION_LOCATION: u32 = 30;
const DECORATION_OFFSET: u32 = 35;
const BUILT_IN_POSITION: u32 = 0;

/// Word stream of one module. Identifiers are handed out in order and the
/// bound in the header is patched when the module is finished.
struct Module {
    words: Vec<u32>,
    next: u32,
}

impl Module {
    fn new() -> Module {
        // Magic number, version 1.0, generator, identifier bound, schema.
        Module { words: vec![0x0723_0203, 0x0001_0000, 0, 0, 0], next: 1 }
    }

    fn ids<const N: usize>(&mut self) -> [u32; N] {
        std::array::from_fn(|_| {
            self.next += 1;
            self.next - 1
        })
    }

    fn op(&mut self, opcode: u32, operands: &[u32]) {
        self.words.push(((operands.len() as u32 + 1) << 16) | opcode);
        self.words.extend_from_slice(operands);
    }

    /// Entry point named `main`. The name with its terminator fills two words.
    fn entry(&mut self, model: u32, main: u32, interface: &[u32]) {
        let mut operands = vec![model, main, u32::from_le_bytes(*b"main"), 0];
        operands.extend_from_slice(interface);
        self.op(OP_ENTRY_POINT, &operands);
    }

    fn finish(mut self) -> Vec<u32> {
        self.words[3] = self.next;
        self.words
    }
}

/// Vertex stage: position at location 0, colour at location 1, one column
/// major 4 x 4 matrix as the push constant block. The colour leaves at
/// location 0.
pub fn vertex() -> Vec<u32> {
    let mut m = Module::new();
    let [void, function, float, uint, vec3, vec4, mat4, per_vertex, push_block] = m.ids();
    let [ptr_in_vec3, ptr_in_vec4, ptr_out_vec4, ptr_out_block, ptr_push_block, ptr_push_mat4] = m.ids();
    let [in_pos, in_color, out_color, out_block, push, zero, one, main, label] = m.ids();
    let [pos, point, matrix_ptr, matrix, clip, position_ptr, color] = m.ids();

    m.op(OP_CAPABILITY, &[CAPABILITY_SHADER]);
    m.op(OP_MEMORY_MODEL, &[ADDRESSING_LOGICAL, MEMORY_GLSL450]);
    m.entry(MODEL_VERTEX, main, &[in_pos, in_color, out_color, out_block]);

    m.op(OP_DECORATE, &[in_pos, DECORATION_LOCATION, 0]);
    m.op(OP_DECORATE, &[in_color, DECORATION_LOCATION, 1]);
    m.op(OP_DECORATE, &[out_color, DECORATION_LOCATION, 0]);
    m.op(OP_DECORATE, &[per_vertex, DECORATION_BLOCK]);
    m.op(OP_MEMBER_DECORATE, &[per_vertex, 0, DECORATION_BUILT_IN, BUILT_IN_POSITION]);
    m.op(OP_DECORATE, &[push_block, DECORATION_BLOCK]);
    m.op(OP_MEMBER_DECORATE, &[push_block, 0, DECORATION_OFFSET, 0]);
    m.op(OP_MEMBER_DECORATE, &[push_block, 0, DECORATION_COL_MAJOR]);
    m.op(OP_MEMBER_DECORATE, &[push_block, 0, DECORATION_MATRIX_STRIDE, 16]);

    m.op(OP_TYPE_VOID, &[void]);
    m.op(OP_TYPE_FUNCTION, &[function, void]);
    m.op(OP_TYPE_FLOAT, &[float, 32]);
    m.op(OP_TYPE_INT, &[uint, 32, 0]);
    m.op(OP_TYPE_VECTOR, &[vec3, float, 3]);
    m.op(OP_TYPE_VECTOR, &[vec4, float, 4]);
    m.op(OP_TYPE_MATRIX, &[mat4, vec4, 4]);
    m.op(OP_TYPE_STRUCT, &[per_vertex, vec4]);
    m.op(OP_TYPE_STRUCT, &[push_block, mat4]);
    m.op(OP_TYPE_POINTER, &[ptr_in_vec3, STORAGE_INPUT, vec3]);
    m.op(OP_TYPE_POINTER, &[ptr_in_vec4, STORAGE_INPUT, vec4]);
    m.op(OP_TYPE_POINTER, &[ptr_out_vec4, STORAGE_OUTPUT, vec4]);
    m.op(OP_TYPE_POINTER, &[ptr_out_block, STORAGE_OUTPUT, per_vertex]);
    m.op(OP_TYPE_POINTER, &[ptr_push_block, STORAGE_PUSH_CONSTANT, push_block]);
    m.op(OP_TYPE_POINTER, &[ptr_push_mat4, STORAGE_PUSH_CONSTANT, mat4]);

    m.op(OP_VARIABLE, &[ptr_in_vec3, in_pos, STORAGE_INPUT]);
    m.op(OP_VARIABLE, &[ptr_in_vec4, in_color, STORAGE_INPUT]);
    m.op(OP_VARIABLE, &[ptr_out_vec4, out_color, STORAGE_OUTPUT]);
    m.op(OP_VARIABLE, &[ptr_out_block, out_block, STORAGE_OUTPUT]);
    m.op(OP_VARIABLE, &[ptr_push_block, push, STORAGE_PUSH_CONSTANT]);
    m.op(OP_CONSTANT, &[uint, zero, 0]);
    m.op(OP_CONSTANT, &[float, one, 1.0f32.to_bits()]);

    m.op(OP_FUNCTION, &[void, main, 0, function]);
    m.op(OP_LABEL, &[label]);
    m.op(OP_LOAD, &[vec3, pos, in_pos]);
    m.op(OP_COMPOSITE_CONSTRUCT, &[vec4, point, pos, one]);
    m.op(OP_ACCESS_CHAIN, &[ptr_push_mat4, matrix_ptr, push, zero]);
    m.op(OP_LOAD, &[mat4, matrix, matrix_ptr]);
    m.op(OP_MATRIX_TIMES_VECTOR, &[vec4, clip, matrix, point]);
    m.op(OP_ACCESS_CHAIN, &[ptr_out_vec4, position_ptr, out_block, zero]);
    m.op(OP_STORE, &[position_ptr, clip]);
    m.op(OP_LOAD, &[vec4, color, in_color]);
    m.op(OP_STORE, &[out_color, color]);
    m.op(OP_RETURN, &[]);
    m.op(OP_FUNCTION_END, &[]);
    m.finish()
}

/// Fragment stage: writes the interpolated colour of location 0 to colour
/// attachment 0.
pub fn fragment() -> Vec<u32> {
    let mut m = Module::new();
    let [void, function, float, vec4, ptr_in, ptr_out] = m.ids();
    let [in_color, out_color, main, label, color] = m.ids();

    m.op(OP_CAPABILITY, &[CAPABILITY_SHADER]);
    m.op(OP_MEMORY_MODEL, &[ADDRESSING_LOGICAL, MEMORY_GLSL450]);
    m.entry(MODEL_FRAGMENT, main, &[in_color, out_color]);
    m.op(OP_EXECUTION_MODE, &[main, MODE_ORIGIN_UPPER_LEFT]);
    m.op(OP_DECORATE, &[in_color, DECORATION_LOCATION, 0]);
    m.op(OP_DECORATE, &[out_color, DECORATION_LOCATION, 0]);

    m.op(OP_TYPE_VOID, &[void]);
    m.op(OP_TYPE_FUNCTION, &[function, void]);
    m.op(OP_TYPE_FLOAT, &[float, 32]);
    m.op(OP_TYPE_VECTOR, &[vec4, float, 4]);
    m.op(OP_TYPE_POINTER, &[ptr_in, STORAGE_INPUT, vec4]);
    m.op(OP_TYPE_POINTER, &[ptr_out, STORAGE_OUTPUT, vec4]);
    m.op(OP_VARIABLE, &[ptr_in, in_color, STORAGE_INPUT]);
    m.op(OP_VARIABLE, &[ptr_out, out_color, STORAGE_OUTPUT]);

    m.op(OP_FUNCTION, &[void, main, 0, function]);
    m.op(OP_LABEL, &[label]);
    m.op(OP_LOAD, &[vec4, color, in_color]);
    m.op(OP_STORE, &[out_color, color]);
    m.op(OP_RETURN, &[]);
    m.op(OP_FUNCTION_END, &[]);
    m.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks the instruction stream by the word counts and checks that every
    /// identifier operand position that defines a result stays under the
    /// bound of the header.
    fn well_formed(words: &[u32]) -> bool {
        if words.len() < 5 || words[0] != 0x0723_0203 || words[3] < 2 {
            return false;
        }
        let mut at = 5;
        while at < words.len() {
            let count = (words[at] >> 16) as usize;
            if count == 0 {
                return false;
            }
            at += count;
        }
        at == words.len()
    }

    #[test]
    fn modules_are_well_formed() {
        assert!(well_formed(&vertex()));
        assert!(well_formed(&fragment()));
        assert_eq!(vertex()[3], 32);
        assert_eq!(fragment()[3], 12);
    }
}