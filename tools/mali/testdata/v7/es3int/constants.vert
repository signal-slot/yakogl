#version 300 es
// constant expressions of the integer operations and calls, which GLSL evaluates where it needs a constant and NIR folds elsewhere
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
