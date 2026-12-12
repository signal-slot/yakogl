precision mediump float;
precision mediump int;

bool isOk (mat4 a, mat4 b, float eps) { vec4 diff = max(max(abs(a[0]-b[0]), abs(a[1]-b[1])), max(abs(a[2]-b[2]), abs(a[3]-b[3]))); return all(lessThanEqual(diff, vec4(eps))); }
varying vec4 v_in0;
varying vec4 v_in1;
varying vec4 v_in2;
varying vec4 v_in3;
uniform mat4 ref_out0;
mat4 out0;


void main()
{
    ivec4 in0 = ivec4(v_in0 * 1.0025);
ivec4 in1 = ivec4(v_in1 * 1.0025);
ivec4 in2 = ivec4(v_in2 * 1.0025);
ivec4 in3 = ivec4(v_in3 * 1.0025);

    out0 = mat4(in0, in1, in2, in3);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
