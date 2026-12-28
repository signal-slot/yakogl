#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    const float cval = min(vec2 (12.3), float (32.1)).y;
    out0 = cval;
    gl_Position = dEQP_Position;

}
