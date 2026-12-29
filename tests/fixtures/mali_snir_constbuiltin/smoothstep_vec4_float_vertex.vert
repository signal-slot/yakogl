#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    const float cval = smoothstep(float (3.0), float (5.0), vec4 (4.0)).w;
    out0 = cval;
    gl_Position = dEQP_Position;

}
