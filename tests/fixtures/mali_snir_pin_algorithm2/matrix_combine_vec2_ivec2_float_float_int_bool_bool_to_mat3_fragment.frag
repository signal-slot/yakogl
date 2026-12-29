precision mediump float;
precision mediump int;

bool isOk (mat3 a, mat3 b, float eps) { vec3 diff = max(max(abs(a[0]-b[0]), abs(a[1]-b[1])), abs(a[2]-b[2])); return all(lessThanEqual(diff, vec3(eps))); }
varying vec2 in0;
varying vec2 v_in1;
varying float in2;
varying float in3;
varying float v_in4;
varying float v_in5;
varying float v_in6;
uniform mat3 ref_out0;
mat3 out0;


void main()
{
    ivec2 in1 = ivec2(v_in1 * 1.0025);
int in4 = int(v_in4 * 1.0025);
bool in5 = bool(v_in5);
bool in6 = bool(v_in6);

    out0 = mat3(in0, in1, in2, in3, in4, in5, in6);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
