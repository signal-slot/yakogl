#version 300 es
// three outputs of mixed precision, one written in a branch before the others
precision highp float;
in highp vec4 v_v;
uniform highp vec4 u_f;
layout(location = 1) out mediump float o_a;
layout(location = 2) out highp float o_b;
layout(location = 3) out mediump vec3 o_c;
void main() {
    if (v_v.x > 0.5) o_c = (v_v + u_f).xyz;
    o_a = (v_v * u_f).w;
    o_a += v_v.x;
    o_b = u_f.w;
}
