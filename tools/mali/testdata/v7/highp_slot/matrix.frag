#version 300 es
precision highp float;
precision highp int;
in mediump vec4 v_v;
in highp vec4 v_w;
uniform highp vec4 u_w;
uniform mediump mat2 u_a[4];
uniform highp mat2 u_b;
layout(location = 0) out highp vec4 o_c;
void main() {
    o_c = vec4(u_a[int(v_w.x)] * (u_b * v_v.xy), 0.0, 1.0);
}
