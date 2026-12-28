#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float v_out0;
bool out0;

void main()
{
    const bool cval = equal(vec4 (1.0), vec4 (1.2)).w;
    out0 = cval;
    gl_Position = dEQP_Position;
v_out0 = float(out0);

}
