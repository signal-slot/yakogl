#version 300 es
// << and >> of ints and uints, by a vector and by a scalar, by an int and by a uint count
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
