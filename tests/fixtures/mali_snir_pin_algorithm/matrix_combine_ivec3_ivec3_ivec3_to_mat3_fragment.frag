precision mediump float;
precision mediump int;

bool isOk (mat3 a, mat3 b, float eps) { vec3 diff = max(max(abs(a[0]-b[0]), abs(a[1]-b[1])), abs(a[2]-b[2])); return all(lessThanEqual(diff, vec3(eps))); }
varying vec3 v_in0;
varying vec3 v_in1;
varying vec3 v_in2;
uniform mat3 ref_out0;
mat3 out0;


void main()
{
    ivec3 in0 = ivec3(v_in0 * 1.0025);
ivec3 in1 = ivec3(v_in1 * 1.0025);
ivec3 in2 = ivec3(v_in2 * 1.0025);

    out0 = mat3(in0, in1, in2);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
