#version 300 es
// &, |, ^ and ~ of ints: vectors, a vector and a scalar, and the reductions GLSL's do_rebalance_tree balances
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
