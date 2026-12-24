#version 100
precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
int out0;


struct S { int val; };

void main()
{
    int in0 = int(a_in0);

    int S = S(in0).val;
    out0 = S;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
