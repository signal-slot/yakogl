#version 100
precision highp float;
precision highp int;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;

void main()
{
    const float cval = mix(vec4 (10.0), vec4 (20.0), vec4(0.75)).w;
    out0 = cval;
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
