#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    const float cval = clamp(vec3 (42.1), float (10.0), float (15.0)).z;
    out0 = cval;
    gl_Position = dEQP_Position;

}
