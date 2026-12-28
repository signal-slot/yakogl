#version 300 es
// 2D array look-ups: the layer rounded in the shader (F32_TO_U32.rtne)
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
