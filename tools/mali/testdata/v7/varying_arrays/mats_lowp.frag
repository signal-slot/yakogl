#version 300 es
layout(location = 0) out mediump vec4 o_color;
uniform highp vec4 u_scale;
uniform highp vec4 u_bias;
smooth in lowp mat2 v_a[1];
smooth in lowp mat2 v_b[2];
void main() {
    highp vec4 res = vec4(0.0);
    res += vec2(v_a[0][0]).xxyy;
    res += vec2(v_a[0][1]).xxyy;
    res += vec2(v_b[0][0]).xxyy;
    res += vec2(v_b[0][1]).xxyy;
    res += vec2(v_b[1][0]).xxyy;
    res += vec2(v_b[1][1]).xxyy;
    o_color = res * u_scale + u_bias;
}
