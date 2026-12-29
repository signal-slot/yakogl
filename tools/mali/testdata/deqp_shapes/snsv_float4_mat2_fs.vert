#version 100
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float in0;
attribute float a_in1;
varying float in1;
attribute float a_in2;
varying float in2;
attribute float a_in3;
varying float in3;

void main()
{
    gl_Position = dEQP_Position;
    in0 = a_in0;
    in1 = a_in1;
    in2 = a_in2;
    in3 = a_in3;
}
