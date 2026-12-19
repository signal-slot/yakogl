precision highp float;
attribute highp vec4 dEQP_Position;
attribute vec4 in0;
varying float out0;

float sum(vec4 v) { return (v.x + v.y + v.z + v.w); }

void main()
{
    out0 = sum(in0 + in0.wzyx);
    gl_Position = dEQP_Position;
}
