#version 100
precision highp float;
precision highp int;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;

void main()
{
    const float cval = max(vec3 (12.3), vec3 (32.1)).z;
    out0 = cval;
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
