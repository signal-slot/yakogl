precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec2 a_in0;
varying float v_out0;
int out0;


void main()
{
    ivec2 in0 = ivec2(a_in0);

    out0 = in0.x;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
