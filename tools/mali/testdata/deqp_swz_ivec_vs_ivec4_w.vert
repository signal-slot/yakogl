precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying float v_out0;
int out0;


void main()
{
    ivec4 in0 = ivec4(a_in0);

    out0 = in0.w;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
