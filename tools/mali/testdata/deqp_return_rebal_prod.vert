precision highp float;
attribute highp vec4 dEQP_Position;
attribute vec4 in0;
varying float out0;

float prod(vec4 v) { return (v.x * v.y * v.z * v.w); }

void main()
{
    out0 = prod(in0);
    gl_Position = dEQP_Position;
}
