#version 300 es
// three outputs of mixed precision, one written in a branch before the others
in highp vec4 a_position;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_position;
    v_v = a_v;
}
