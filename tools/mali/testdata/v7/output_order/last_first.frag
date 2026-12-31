#version 300 es
// two mediump outputs, the last declared written first
precision highp float;
in highp vec4 v_v;
uniform highp vec4 u_f;
layout(location = 3) out mediump vec2 o_a;
layout(location = 2) out mediump vec2 o_b;
void main() {
    o_b = v_v.zw + u_f.xy;
    o_a = v_v.xy;
}
