#version 100
precision highp float;
precision highp int;

attribute highp vec4 dEQP_Position;
attribute vec4 a_in0;
varying vec4 v_in0;
attribute vec4 a_in1;
varying vec4 v_in1;
attribute vec4 a_in2;
varying vec4 v_in2;
attribute vec4 a_in3;
varying vec4 v_in3;

void main()
{
    gl_Position = dEQP_Position;
    v_in0 = a_in0;
    v_in1 = a_in1;
    v_in2 = a_in2;
    v_in3 = a_in3;
}
