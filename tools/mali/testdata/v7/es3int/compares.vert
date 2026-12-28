#version 300 es
// the compares of uints, an operand order of glsl_to_nir's its own for > and <=
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
