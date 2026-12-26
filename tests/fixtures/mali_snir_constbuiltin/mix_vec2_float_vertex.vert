#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    const float cval = mix(vec2 (10.0), vec2 (20.0), float(0.75)).y;
    out0 = cval;
    gl_Position = dEQP_Position;

}
