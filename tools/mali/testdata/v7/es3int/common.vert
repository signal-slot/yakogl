#version 300 es
// min, max, clamp, abs and sign of ints and uints, constant bounds and scalar ones
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
