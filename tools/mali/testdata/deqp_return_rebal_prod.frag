#version 100
precision mediump float;

varying float out0;

void main()
{
    gl_FragColor = vec4(out0, out0, out0, 1.0);
}
