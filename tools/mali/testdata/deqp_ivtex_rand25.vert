attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType2
{
	bvec3 m0;
	mediump ivec3 m1;
	mediump sampler2D m2;
	mediump mat2 m3;
};
struct structType1
{
	mediump vec4 m0;
	mediump ivec3 m1;
	structType2 m2;
};
struct structType0
{
	structType1 m0[4];
};
uniform structType0 u_var0;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(u_var0.m0[0].m0, vec4(-3.14, 4.31, -9.22, -5.53));
	v_vtxOut *= compare_ivec3(u_var0.m0[0].m1, ivec3(7, -6, -9));
	v_vtxOut *= compare_bvec3(u_var0.m0[0].m2.m0, bvec3(true, false, false));
	v_vtxOut *= compare_ivec3(u_var0.m0[0].m2.m1, ivec3(-1, 4, 10));
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0[0].m2.m2, vec2(0.0)), vec4(0.43, 0.88, 0.77, 0.55));
	v_vtxOut *= compare_mat2(u_var0.m0[0].m2.m3, mat2(-2.95, 0.05, -8.77, -9.42));
	v_vtxOut *= compare_vec4(u_var0.m0[1].m0, vec4(3.63, -7.93, 3.69, 9.02));
	v_vtxOut *= compare_ivec3(u_var0.m0[1].m1, ivec3(7, -2, 10));
	v_vtxOut *= compare_bvec3(u_var0.m0[1].m2.m0, bvec3(false, false, true));
	v_vtxOut *= compare_ivec3(u_var0.m0[1].m2.m1, ivec3(2, 9, -4));
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0[1].m2.m2, vec2(0.0)), vec4(0.34, 0.47, 0.13, 0.48));
	v_vtxOut *= compare_mat2(u_var0.m0[1].m2.m3, mat2(3.18, 6.52, -1.62, -5.27));
	v_vtxOut *= compare_vec4(u_var0.m0[2].m0, vec4(-8.57, -8.47, -3.30, 9.39));
	v_vtxOut *= compare_ivec3(u_var0.m0[2].m1, ivec3(1, 1, 7));
	v_vtxOut *= compare_bvec3(u_var0.m0[2].m2.m0, bvec3(true, true, true));
	v_vtxOut *= compare_ivec3(u_var0.m0[2].m2.m1, ivec3(-9, 9, 3));
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0[2].m2.m2, vec2(0.0)), vec4(0.58, 0.93, 0.52, 0.18));
	v_vtxOut *= compare_mat2(u_var0.m0[2].m2.m3, mat2(-1.31, 0.73, -2.39, -9.12));
	v_vtxOut *= compare_vec4(u_var0.m0[3].m0, vec4(-0.67, 8.94, 8.02, -8.67));
	v_vtxOut *= compare_ivec3(u_var0.m0[3].m1, ivec3(-5, 9, -3));
	v_vtxOut *= compare_bvec3(u_var0.m0[3].m2.m0, bvec3(true, false, false));
	v_vtxOut *= compare_ivec3(u_var0.m0[3].m2.m1, ivec3(1, -6, -1));
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0[3].m2.m2, vec2(0.0)), vec4(0.99, 0.25, 0.08, 0.78));
	v_vtxOut *= compare_mat2(u_var0.m0[3].m2.m3, mat2(-4.48, -5.74, 8.15, 1.20));
}
