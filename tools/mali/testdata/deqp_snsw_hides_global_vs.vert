#version 100
precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
int out0;


int a = -1;

int func (int a) { return a; }

void main()
{
    int in0 = int(a_in0);

    out0 = func(in0);
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
