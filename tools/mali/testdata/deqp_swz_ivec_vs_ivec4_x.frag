#version 100
precision mediump float;
precision mediump int;

bool isOk (float a, int b) { return (int(floor(a + 0.5)) == b); }

varying float v_out0;
uniform int ref_out0;

void main()
{
    bool RES = isOk(v_out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);
}
