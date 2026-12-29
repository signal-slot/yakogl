#version 100
precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_out0;
int out0;


int a = 5;

void main()
{
    int in0 = int(a_in0);

    int i = 0;
    while (bool a = (i < 1))
    {
        i++;
    }
    out0 = in0 + a - 5;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
