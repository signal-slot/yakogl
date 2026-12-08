attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType2
{
	mediump ivec3 m0;
	mediump mat4 m1;
	mediump ivec4 m2;
	mediump float m3;
};
struct structType1
{
	mediump sampler2D m0;
	structType2 m1[5];
};
struct structType0
{
	structType1 m0;
};
uniform structType0 u_var0;
uniform bvec3 u_var1[1];
uniform bvec3 u_var2;
uniform mediump float u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0.m0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_ivec3(u_var0.m0.m1[0].m0, ivec3(0, 0, 0));
	v_vtxOut *= compare_mat4(u_var0.m0.m1[0].m1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_ivec4(u_var0.m0.m1[0].m2, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_float(u_var0.m0.m1[0].m3, 0.00);
	v_vtxOut *= compare_ivec3(u_var0.m0.m1[1].m0, ivec3(0, 0, 0));
	v_vtxOut *= compare_mat4(u_var0.m0.m1[1].m1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_ivec4(u_var0.m0.m1[1].m2, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_float(u_var0.m0.m1[1].m3, 0.00);
	v_vtxOut *= compare_ivec3(u_var0.m0.m1[2].m0, ivec3(0, 0, 0));
	v_vtxOut *= compare_mat4(u_var0.m0.m1[2].m1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_ivec4(u_var0.m0.m1[2].m2, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_float(u_var0.m0.m1[2].m3, 0.00);
	v_vtxOut *= compare_ivec3(u_var0.m0.m1[3].m0, ivec3(0, 0, 0));
	v_vtxOut *= compare_mat4(u_var0.m0.m1[3].m1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_ivec4(u_var0.m0.m1[3].m2, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_float(u_var0.m0.m1[3].m3, 0.00);
	v_vtxOut *= compare_ivec3(u_var0.m0.m1[4].m0, ivec3(0, 0, 0));
	v_vtxOut *= compare_mat4(u_var0.m0.m1[4].m1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_ivec4(u_var0.m0.m1[4].m2, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_float(u_var0.m0.m1[4].m3, 0.00);
	v_vtxOut *= compare_bvec3(u_var1[0], bvec3(false, false, false));
	v_vtxOut *= compare_bvec3(u_var2, bvec3(false, false, false));
	v_vtxOut *= compare_float(u_var3, 0.00);
}
