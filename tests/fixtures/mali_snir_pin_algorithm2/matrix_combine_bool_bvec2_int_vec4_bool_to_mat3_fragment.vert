#version 100
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying float v_in0;
attribute vec2 a_in1;
varying vec2 v_in1;
attribute float a_in2;
varying float v_in2;
attribute vec4 a_in3;
varying vec4 in3;
attribute float a_in4;
varying float v_in4;

void main()
{
    gl_Position = dEQP_Position;
    v_in0 = a_in0;
    v_in1 = a_in1;
    v_in2 = a_in2;
    in3 = a_in3;
    v_in4 = a_in4;
}
