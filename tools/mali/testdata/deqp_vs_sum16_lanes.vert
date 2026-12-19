precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec4 in0;
varying float out0;
void main()
{
    out0 = in0.x + in0.y + in0.z + in0.w;
    gl_Position = dEQP_Position;
}
